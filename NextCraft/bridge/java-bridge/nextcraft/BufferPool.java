package nextcraft;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ConcurrentLinkedDeque;

public final class BufferPool implements AutoCloseable {
    private final int maxPerBucket;
    private final Map<Integer, ConcurrentLinkedDeque<ByteBuffer>> free = new ConcurrentHashMap<>();
    private final Set<ByteBuffer> inUse =
            Collections.synchronizedSet(Collections.newSetFromMap(new IdentityHashMap<>()));

    public BufferPool() {
        this(64);
    }

    public BufferPool(int maxPerBucket) {
        if (maxPerBucket <= 0) {
            throw new IllegalArgumentException("maxPerBucket must be positive");
        }
        this.maxPerBucket = maxPerBucket;
    }

    public ByteBuffer acquire(int capacity) {
        if (capacity <= 0) {
            throw new IllegalArgumentException("capacity must be positive");
        }
        ConcurrentLinkedDeque<ByteBuffer> bucket = free.get(capacity);
        ByteBuffer buffer = bucket == null ? null : bucket.poll();
        if (buffer == null) {
            buffer = ByteBuffer.allocateDirect(capacity);
        } else {
            buffer.clear();
        }
        buffer.order(ByteOrder.LITTLE_ENDIAN);
        if (!inUse.add(buffer)) {
            throw new IllegalStateException("buffer is already leased");
        }
        return buffer;
    }

    public void release(ByteBuffer buffer) {
        if (buffer == null) {
            return;
        }
        if (!buffer.isDirect()) {
            throw new IllegalArgumentException("only direct buffers can be pooled");
        }
        if (!inUse.remove(buffer)) {
            throw new IllegalStateException("buffer is not leased by this pool");
        }
        buffer.clear();
        ConcurrentLinkedDeque<ByteBuffer> bucket =
                free.computeIfAbsent(buffer.capacity(), key -> new ConcurrentLinkedDeque<>());
        if (bucket.size() < maxPerBucket) {
            bucket.offer(buffer);
        }
    }

    public int pooledBuffers() {
        int total = 0;
        for (ConcurrentLinkedDeque<ByteBuffer> bucket : free.values()) {
            total += bucket.size();
        }
        return total;
    }

    @Override
    public void close() {
        free.clear();
        inUse.clear();
    }
}
