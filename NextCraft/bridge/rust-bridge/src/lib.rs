use jni::objects::{JByteBuffer, JClass};
use jni::sys::{jint, jlong};
use jni::JNIEnv;
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

const MAGIC: u32 = 0x3154_434E;
const VERSION: u16 = 1;
const HEADER_SIZE: usize = 32;
const CHUNK_BLOCKS: usize = 16 * 384 * 16;
const MAX_PALETTE_LEN: usize = 65536;
const MAX_PENDING_TASKS: usize = 4096;
const RESULT_RECORD_SIZE: usize = 16;

#[derive(Debug, Clone, Copy)]
struct ChunkHeader {
    palette_len: usize,
    bits_per_index: usize,
    palette_offset: usize,
    packed_offset: usize,
}

#[derive(Debug)]
enum BridgeError {
    Invalid(String),
    Panic,
}

impl BridgeError {
    fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid(message.into())
    }
}

fn read_u16(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([data[offset], data[offset + 1]])
}

fn read_u32(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

fn read_i32(data: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

#[cfg(test)]
fn write_u16(data: &mut [u8], offset: usize, value: u16) {
    data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
fn write_u32(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_i32(data: &mut [u8], offset: usize, value: i32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn bits_for_palette_len(palette_len: usize) -> usize {
    if palette_len <= 1 {
        0
    } else {
        (usize::BITS - (palette_len - 1).leading_zeros()) as usize
    }
}

fn packed_len_for(blocks: usize, bits: usize) -> usize {
    if bits == 0 {
        0
    } else {
        (blocks * bits).div_ceil(8)
    }
}

fn parse_header(data: &[u8]) -> Result<ChunkHeader, BridgeError> {
    if data.len() < HEADER_SIZE {
        return Err(BridgeError::invalid("chunk buffer smaller than header"));
    }
    if read_u32(data, 0) != MAGIC {
        return Err(BridgeError::invalid("bad chunk magic"));
    }
    if read_u16(data, 4) != VERSION {
        return Err(BridgeError::invalid("unsupported chunk format version"));
    }
    if read_u16(data, 6) != HEADER_SIZE as u16 {
        return Err(BridgeError::invalid("unexpected chunk header size"));
    }
    if read_u32(data, 8) as usize != CHUNK_BLOCKS {
        return Err(BridgeError::invalid("unexpected chunk block count"));
    }
    let palette_len = read_u32(data, 12) as usize;
    let _chunk_x = read_i32(data, 16);
    let _chunk_z = read_i32(data, 20);
    let bits_per_index = data[24] as usize;
    if data[25] != 0 || data[26] != 0 || data[27] != 0 {
        return Err(BridgeError::invalid("chunk header reserved bytes are not zero"));
    }
    let packed_len_field = read_u32(data, 28) as usize;

    if palette_len == 0 || palette_len > MAX_PALETTE_LEN {
        return Err(BridgeError::invalid("chunk palette length out of range"));
    }
    let expected_bits = bits_for_palette_len(palette_len);
    if bits_per_index != expected_bits {
        return Err(BridgeError::invalid("chunk bits-per-index mismatch"));
    }
    let packed_len = packed_len_for(CHUNK_BLOCKS, bits_per_index);
    if packed_len_field != packed_len {
        return Err(BridgeError::invalid("chunk packed length mismatch"));
    }
    let palette_offset = HEADER_SIZE;
    let packed_offset = palette_offset + palette_len * 2;
    let total = packed_offset + packed_len;
    if data.len() != total {
        return Err(BridgeError::invalid("chunk buffer size does not match format"));
    }

    Ok(ChunkHeader {
        palette_len,
        bits_per_index,
        palette_offset,
        packed_offset,
    })
}

fn read_bits(data: &[u8], bit_pos: usize, bits: usize) -> u32 {
    if bits == 0 {
        return 0;
    }
    let byte_pos = bit_pos / 8;
    let shift = bit_pos % 8;
    let mut value = 0u32;
    let bytes_needed = ((shift + bits) + 7) / 8;
    for i in 0..bytes_needed {
        let idx = byte_pos + i;
        if idx < data.len() {
            value |= (data[idx] as u32) << (8 * i);
        }
    }
    (value >> shift) & ((1u32 << bits) - 1)
}

fn palette_id(palette: &[u8], index: usize) -> u16 {
    read_u16(palette, index * 2)
}

fn transform_palette(palette: &mut [u8]) {
    for entry in palette.chunks_exact_mut(2) {
        let id = u16::from_le_bytes([entry[0], entry[1]]);
        if id == 1 {
            entry.copy_from_slice(&2u16.to_le_bytes());
        }
    }
}

fn count_solid_blocks(
    packed: &[u8],
    bits_per_index: usize,
    palette: &[u8],
    palette_len: usize,
) -> Result<i32, BridgeError> {
    if bits_per_index == 0 {
        let id = palette_id(palette, 0);
        return Ok(if id != 0 { CHUNK_BLOCKS as i32 } else { 0 });
    }

    let mut solid = 0i32;
    for block in 0..CHUNK_BLOCKS {
        let index = read_bits(packed, block * bits_per_index, bits_per_index) as usize;
        if index >= palette_len {
            return Err(BridgeError::invalid("packed palette index out of range"));
        }
        if palette_id(palette, index) != 0 {
            solid += 1;
        }
    }
    Ok(solid)
}

fn process_chunk(data: &mut [u8]) -> Result<i32, BridgeError> {
    let header = parse_header(data)?;
    let packed_offset = header.packed_offset;
    let (before_packed, packed) = data.split_at_mut(packed_offset);
    let palette_start = header.palette_offset;
    let palette_end = packed_offset;
    let palette = &mut before_packed[palette_start..palette_end];

    transform_palette(palette);
    count_solid_blocks(packed, header.bits_per_index, palette, header.palette_len)
}

fn process_raw(ptr: *mut u8, len: usize) -> Result<i32, BridgeError> {
    let data = unsafe { std::slice::from_raw_parts_mut(ptr, len) };
    match catch_unwind(AssertUnwindSafe(|| process_chunk(data))) {
        Ok(result) => result,
        Err(_) => Err(BridgeError::Panic),
    }
}

fn direct_buffer_parts<'l>(
    env: &JNIEnv<'l>,
    buffer: &JByteBuffer<'l>,
) -> Result<(*mut u8, usize), BridgeError> {
    let ptr = env
        .get_direct_buffer_address(buffer)
        .map_err(|_| BridgeError::invalid("buffer is not a direct ByteBuffer"))?;
    let len = env
        .get_direct_buffer_capacity(buffer)
        .map_err(|_| BridgeError::invalid("cannot read direct buffer capacity"))?;
    Ok((ptr, len))
}

fn throw_invalid(env: &mut JNIEnv, message: &str) {
    let _ = env.throw_new("java/lang/IllegalArgumentException", message);
}

fn throw_panic(env: &mut JNIEnv) {
    let _ = env.throw_new("java/lang/IllegalStateException", "native chunk processing panicked");
}

fn handle_process_result(env: &mut JNIEnv, result: Result<i32, BridgeError>) -> jint {
    match result {
        Ok(solid) => solid,
        Err(BridgeError::Invalid(message)) => {
            throw_invalid(env, &message);
            -1
        }
        Err(BridgeError::Panic) => {
            throw_panic(env);
            -1
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_nextcraft_Bridge_processChunk<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    buffer: JByteBuffer<'l>,
) -> jint {
    let result = direct_buffer_parts(&env, &buffer).and_then(|(ptr, len)| process_raw(ptr, len));
    handle_process_result(&mut env, result)
}

#[no_mangle]
pub extern "system" fn Java_nextcraft_Bridge_sumBuffer<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    buffer: JByteBuffer<'l>,
) -> jint {
    let result = direct_buffer_parts(&env, &buffer).and_then(|(ptr, len)| {
        let data = unsafe { std::slice::from_raw_parts(ptr, len) };
        match catch_unwind(AssertUnwindSafe(|| {
            data.iter().fold(0i32, |acc, byte| acc.wrapping_add(*byte as i32))
        })) {
            Ok(sum) => Ok(sum),
            Err(_) => Err(BridgeError::Panic),
        }
    });
    handle_process_result(&mut env, result)
}

struct Task {
    id: u64,
    ptr: *mut u8,
    len: usize,
}

unsafe impl Send for Task {}

#[derive(Clone, Copy)]
struct TaskResult {
    id: u64,
    status: i32,
    solid: i32,
}

#[derive(Default)]
struct AsyncState {
    inflight: usize,
    results: VecDeque<TaskResult>,
    completed: u64,
    failed: u64,
}

struct AsyncEngine {
    tx: mpsc::Sender<Task>,
    state: Arc<Mutex<AsyncState>>,
}

static ENGINE: OnceLock<AsyncEngine> = OnceLock::new();

fn engine() -> &'static AsyncEngine {
    ENGINE.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Task>();
        let state = Arc::new(Mutex::new(AsyncState::default()));
        let worker_state = Arc::clone(&state);
        thread::Builder::new()
            .name("nextcraft-chunk-worker".to_string())
            .spawn(move || worker(rx, worker_state))
            .expect("failed to spawn nextcraft chunk worker");
        AsyncEngine { tx, state }
    })
}

fn worker(rx: mpsc::Receiver<Task>, state: Arc<Mutex<AsyncState>>) {
    while let Ok(task) = rx.recv() {
        let id = task.id;
        let result = process_raw(task.ptr, task.len);
        let mut state = state.lock().expect("async state poisoned");
        state.inflight = state.inflight.saturating_sub(1);
        match result {
            Ok(solid) => {
                state.completed += 1;
                state.results.push_back(TaskResult {
                    id,
                    status: 0,
                    solid,
                });
            }
            Err(BridgeError::Invalid(_)) => {
                state.failed += 1;
                state.results.push_back(TaskResult {
                    id,
                    status: 1,
                    solid: -1,
                });
            }
            Err(BridgeError::Panic) => {
                state.failed += 1;
                state.results.push_back(TaskResult {
                    id,
                    status: 2,
                    solid: -1,
                });
            }
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_nextcraft_Bridge_submitChunkTask<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    task_id: jlong,
    buffer: JByteBuffer<'l>,
) -> jint {
    let (ptr, len) = match direct_buffer_parts(&env, &buffer) {
        Ok(parts) => parts,
        Err(error) => {
            if let BridgeError::Invalid(message) = error {
                throw_invalid(&mut env, &message);
            }
            return -1;
        }
    };

    let engine = engine();
    {
        let mut state = engine.state.lock().expect("async state poisoned");
        if state.inflight + state.results.len() >= MAX_PENDING_TASKS {
            return -2;
        }
        state.inflight += 1;
    }

    let task = Task {
        id: task_id as u64,
        ptr,
        len,
    };
    if engine.tx.send(task).is_err() {
        let mut state = engine.state.lock().expect("async state poisoned");
        state.inflight = state.inflight.saturating_sub(1);
        let _ = env.throw_new("java/lang/IllegalStateException", "chunk worker is unavailable");
        return -3;
    }
    0
}

#[no_mangle]
pub extern "system" fn Java_nextcraft_Bridge_pollChunkResults<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    buffer: JByteBuffer<'l>,
) -> jint {
    let (ptr, len) = match direct_buffer_parts(&env, &buffer) {
        Ok(parts) => parts,
        Err(error) => {
            if let BridgeError::Invalid(message) = error {
                throw_invalid(&mut env, &message);
            }
            return -1;
        }
    };
    if len == 0 {
        return 0;
    }
    if len % RESULT_RECORD_SIZE != 0 {
        throw_invalid(&mut env, "result buffer size must be a multiple of 16 bytes");
        return -1;
    }

    let max_records = len / RESULT_RECORD_SIZE;
    let engine = engine();
    let records: Vec<TaskResult> = {
        let mut state = engine.state.lock().expect("async state poisoned");
        (0..max_records)
            .map_while(|_| state.results.pop_front())
            .collect()
    };

    let out = unsafe { std::slice::from_raw_parts_mut(ptr, len) };
    for (index, record) in records.iter().enumerate() {
        let offset = index * RESULT_RECORD_SIZE;
        write_u64(out, offset, record.id);
        write_i32(out, offset + 8, record.status);
        write_i32(out, offset + 12, record.solid);
    }
    records.len() as jint
}

#[no_mangle]
pub extern "system" fn Java_nextcraft_Bridge_pendingChunkTasks<'l>(
    _env: JNIEnv<'l>,
    _class: JClass<'l>,
) -> jint {
    let engine = engine();
    let state = engine.state.lock().expect("async state poisoned");
    (state.inflight + state.results.len()).min(i32::MAX as usize) as jint
}

fn write_u64(data: &mut [u8], offset: usize, value: u64) {
    data[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_test_chunk(palette: &[u16], indices: &[u32]) -> Vec<u8> {
        let bits = bits_for_palette_len(palette.len());
        let packed_len = packed_len_for(CHUNK_BLOCKS, bits);
        let mut data = vec![0u8; HEADER_SIZE + palette.len() * 2 + packed_len];
        write_u32(&mut data, 0, MAGIC);
        write_u16(&mut data, 4, VERSION);
        write_u16(&mut data, 6, HEADER_SIZE as u16);
        write_u32(&mut data, 8, CHUNK_BLOCKS as u32);
        write_u32(&mut data, 12, palette.len() as u32);
        write_i32(&mut data, 16, 0);
        write_i32(&mut data, 20, 0);
        data[24] = bits as u8;
        write_u32(&mut data, 28, packed_len as u32);
        for (i, id) in palette.iter().enumerate() {
            write_u16(&mut data, HEADER_SIZE + i * 2, *id);
        }
        let packed_offset = HEADER_SIZE + palette.len() * 2;
        for (block, index) in indices.iter().enumerate() {
            let value = *index;
            for bit in 0..bits {
                if ((value >> bit) & 1) != 0 {
                    let pos = block * bits + bit;
                    data[packed_offset + pos / 8] |= 1 << (pos % 8);
                }
            }
        }
        data
    }

    fn indices_for_test() -> Vec<u32> {
        (0..CHUNK_BLOCKS)
            .map(|i| match i % 4 {
                0 => 0,
                1 => 1,
                2 => 2,
                _ => 1,
            })
            .collect()
    }

    #[test]
    fn parses_and_processes_packed_chunk() {
        let indices = indices_for_test();
        let mut data = encode_test_chunk(&[0, 1, 2], &indices);
        let solid = process_chunk(&mut data).expect("process chunk");
        assert_eq!(solid, (CHUNK_BLOCKS * 3 / 4) as i32);
        assert_eq!(palette_id(&data[HEADER_SIZE..HEADER_SIZE + 6], 1), 2);
        assert_eq!(palette_id(&data[HEADER_SIZE..HEADER_SIZE + 6], 2), 2);
    }

    #[test]
    fn single_palette_entry_is_constant_time() {
        let indices = vec![0u32; CHUNK_BLOCKS];
        let mut data = encode_test_chunk(&[1], &indices);
        assert_eq!(data.len(), HEADER_SIZE + 2);
        let solid = process_chunk(&mut data).expect("process chunk");
        assert_eq!(solid, CHUNK_BLOCKS as i32);
        assert_eq!(palette_id(&data[HEADER_SIZE..HEADER_SIZE + 2], 0), 2);
    }

    #[test]
    fn rejects_bad_magic_and_size() {
        let indices = indices_for_test();
        let mut data = encode_test_chunk(&[0, 1], &indices);
        data[0] = 0;
        assert!(matches!(process_chunk(&mut data), Err(BridgeError::Invalid(_))));

        let mut data = encode_test_chunk(&[0, 1], &indices);
        data.pop();
        assert!(matches!(process_chunk(&mut data), Err(BridgeError::Invalid(_))));
    }

    #[test]
    fn rejects_out_of_range_palette_index() {
        let mut indices = indices_for_test();
        indices[10] = 3;
        let mut data = encode_test_chunk(&[0, 1, 2], &indices);
        assert!(matches!(process_chunk(&mut data), Err(BridgeError::Invalid(_))));
    }
}
