use jni::objects::{JByteBuffer, JClass};
use jni::sys::jint;
use jni::JNIEnv;

/// Считает непустые блоки (u16, 0 = воздух) и заменяет блок 1 на блок 2.
fn process(data: &mut [u8]) -> i32 {
    let mut solid = 0;
    for block in data.chunks_exact_mut(2) {
        let id = u16::from_le_bytes([block[0], block[1]]);
        if id != 0 {
            solid += 1;
        }
        if id == 1 {
            block.copy_from_slice(&2u16.to_le_bytes());
        }
    }
    solid
}

/// Возвращает число непустых блоков или -1, если буфер не direct.
#[no_mangle]
pub extern "system" fn Java_nextcraft_Bridge_processChunk<'l>(
    env: JNIEnv<'l>,
    _class: JClass<'l>,
    buffer: JByteBuffer<'l>,
) -> jint {
    let (Ok(ptr), Ok(len)) = (
        env.get_direct_buffer_address(&buffer),
        env.get_direct_buffer_capacity(&buffer),
    ) else {
        return -1;
    };
    // SAFETY: буфер жив на время вызова; Java не должна менять его из другого потока.
    let data = unsafe { std::slice::from_raw_parts_mut(ptr, len) };
    process(data)
}

#[cfg(test)]
mod tests {
    #[test]
    fn counts_and_replaces() {
        let mut d = [0, 0, 1, 0, 5, 0];
        assert_eq!(super::process(&mut d), 2);
        assert_eq!(d, [0, 0, 2, 0, 5, 0]);
    }
}
