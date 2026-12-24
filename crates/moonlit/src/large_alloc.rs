#[cfg(target_os = "macos")]
mod macos {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::ffi::c_void;

    // EXTERNAL(macos): libmalloc retains freed multi-megabyte buffers as dirty pages; bypass it via mmap/munmap.
    pub(crate) const MMAP_THRESHOLD: usize = 1 << 20;
    // EXTERNAL(macos): Anonymous mmap is page-aligned (4 KiB on Intel, 16 KiB on Apple Silicon).
    pub(crate) const MIN_OS_PAGE_ALIGN: usize = 4096;

    const PROT_READ_WRITE: i32 = 0x1 | 0x2;
    const MAP_PRIVATE: i32 = 0x2;
    const MAP_ANON: i32 = 0x1000;

    unsafe extern "C" {
        fn mmap(
            addr: *mut c_void,
            len: usize,
            prot: i32,
            flags: i32,
            fd: i32,
            offset: i64,
        ) -> *mut c_void;
        fn munmap(addr: *mut c_void, len: usize) -> i32;
    }

    pub struct LargeAlloc;

    pub(crate) fn uses_mmap(layout: Layout) -> bool {
        layout.size() >= MMAP_THRESHOLD && layout.align() <= MIN_OS_PAGE_ALIGN
    }

    unsafe fn map(size: usize) -> *mut u8 {
        // SAFETY: Anonymous private mapping with null address hint and fd -1 requests fresh kernel pages.
        let ptr = unsafe {
            mmap(
                std::ptr::null_mut(),
                size,
                PROT_READ_WRITE,
                MAP_PRIVATE | MAP_ANON,
                -1,
                0,
            )
        };
        if ptr as isize == -1 {
            std::ptr::null_mut()
        } else {
            ptr.cast::<u8>()
        }
    }

    // SAFETY: Every allocation routes consistently between mmap and System based solely on Layout.
    unsafe impl GlobalAlloc for LargeAlloc {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            if uses_mmap(layout) {
                // SAFETY: `uses_mmap` guarantees non-zero size and alignment within OS page alignment.
                unsafe { map(layout.size()) }
            } else {
                // SAFETY: Caller upholds `GlobalAlloc::alloc` preconditions.
                unsafe { System.alloc(layout) }
            }
        }

        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            if uses_mmap(layout) {
                // EXTERNAL(posix): Fresh anonymous mmap pages are zero-filled by the kernel.
                // SAFETY: `uses_mmap` guarantees non-zero size and alignment within OS page alignment.
                unsafe { map(layout.size()) }
            } else {
                // SAFETY: Caller upholds `GlobalAlloc::alloc_zeroed` preconditions.
                unsafe { System.alloc_zeroed(layout) }
            }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            if uses_mmap(layout) {
                // SAFETY: `ptr` was returned by `map(layout.size())` for this exact layout.
                unsafe {
                    munmap(ptr.cast::<c_void>(), layout.size());
                }
            } else {
                // SAFETY: `ptr` was allocated by `System` with `layout`.
                unsafe { System.dealloc(ptr, layout) }
            }
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            // SAFETY: Caller guarantees `new_size` satisfies `GlobalAlloc::realloc` layout invariants.
            let new_layout = unsafe { Layout::from_size_align_unchecked(new_size, layout.align()) };
            if !uses_mmap(layout) && !uses_mmap(new_layout) {
                // SAFETY: Both layouts route to `System`.
                return unsafe { System.realloc(ptr, layout, new_size) };
            }
            if uses_mmap(layout) && new_size == layout.size() {
                return ptr;
            }
            // SAFETY: `new_layout` is a valid non-zero layout from caller invariants.
            let next = unsafe { self.alloc(new_layout) };
            if !next.is_null() {
                // SAFETY: `ptr` and `next` are distinct allocations valid for `layout.size()` and `new_size`.
                unsafe {
                    std::ptr::copy_nonoverlapping(ptr, next, layout.size().min(new_size));
                    self.dealloc(ptr, layout);
                }
            }
            next
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) use macos::LargeAlloc;

#[cfg(not(target_os = "macos"))]
pub(crate) use std::alloc::System as LargeAlloc;

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::alloc::{GlobalAlloc as _, Layout};

    use super::LargeAlloc;
    use super::macos::{MIN_OS_PAGE_ALIGN, MMAP_THRESHOLD, uses_mmap};

    #[test]
    fn routes_by_size_and_alignment() {
        assert!(!uses_mmap(Layout::from_size_align(MMAP_THRESHOLD - 1, 8).unwrap()));
        assert!(uses_mmap(Layout::from_size_align(MMAP_THRESHOLD, 8).unwrap()));
        assert!(uses_mmap(
            Layout::from_size_align(MMAP_THRESHOLD, MIN_OS_PAGE_ALIGN).unwrap()
        ));
        assert!(!uses_mmap(
            Layout::from_size_align(MMAP_THRESHOLD, MIN_OS_PAGE_ALIGN * 2).unwrap()
        ));
    }

    #[test]
    fn large_alloc_zeroed_is_zero_filled_and_aligned() {
        let layout = Layout::from_size_align(MMAP_THRESHOLD + 4096, MIN_OS_PAGE_ALIGN).unwrap();
        // SAFETY: Layout has non-zero size and power-of-two alignment.
        let ptr = unsafe { LargeAlloc.alloc_zeroed(layout) };
        assert!(!ptr.is_null());
        assert_eq!(ptr as usize % MIN_OS_PAGE_ALIGN, 0);
        // SAFETY: `ptr` is valid for `layout.size()` initialized zero bytes.
        let slice = unsafe { std::slice::from_raw_parts_mut(ptr, layout.size()) };
        assert!(slice.iter().all(|&byte| byte == 0));
        slice[0] = 0x5a;
        slice[layout.size() - 1] = 0xa5;
        assert_eq!(slice[0], 0x5a);
        assert_eq!(slice[layout.size() - 1], 0xa5);
        // SAFETY: `ptr` was allocated with `layout`.
        unsafe { LargeAlloc.dealloc(ptr, layout) };
    }

    #[test]
    fn realloc_preserves_bytes_across_threshold_boundaries() {
        let small = Layout::from_size_align(1024, 16).unwrap();
        // SAFETY: Valid layout for test allocation; zeroed before forming a slice reference.
        let ptr = unsafe { LargeAlloc.alloc_zeroed(small) };
        assert!(!ptr.is_null());
        // SAFETY: `ptr` is valid for `small.size()` initialized bytes.
        unsafe {
            std::slice::from_raw_parts_mut(ptr, small.size())
                .iter_mut()
                .enumerate()
                .for_each(|(index, slot)| *slot = (index % 251) as u8);
        }

        let large_size = MMAP_THRESHOLD + 128;
        // SAFETY: `ptr` was allocated with `small`, `large_size` is valid for align 16.
        let ptr = unsafe { LargeAlloc.realloc(ptr, small, large_size) };
        assert!(!ptr.is_null());
        // SAFETY: First `small.size()` bytes are initialized and preserved across realloc.
        let prefix = unsafe { std::slice::from_raw_parts(ptr, small.size()) };
        for (index, &byte) in prefix.iter().enumerate() {
            assert_eq!(byte, (index % 251) as u8);
        }
        // SAFETY: Offset `large_size - 1` is within the reallocated buffer.
        unsafe { ptr.add(large_size - 1).write(0x7f) };

        let large = Layout::from_size_align(large_size, 16).unwrap();
        // SAFETY: Reallocating to the exact same size keeps the buffer intact.
        let same = unsafe { LargeAlloc.realloc(ptr, large, large_size) };
        assert_eq!(same, ptr);

        let bigger_size = MMAP_THRESHOLD * 2;
        // SAFETY: `same` was returned by `realloc` with `large`.
        let ptr = unsafe { LargeAlloc.realloc(same, large, bigger_size) };
        assert!(!ptr.is_null());
        // SAFETY: First `small.size()` bytes and offset `large_size - 1` were initialized and preserved.
        unsafe {
            let bigger_prefix = std::slice::from_raw_parts(ptr, small.size());
            assert_eq!(bigger_prefix[0], 0);
            assert_eq!(
                bigger_prefix[small.size() - 1],
                ((small.size() - 1) % 251) as u8
            );
            assert_eq!(ptr.add(large_size - 1).read(), 0x7f);
        }

        let bigger_layout = Layout::from_size_align(bigger_size, 16).unwrap();
        let shrunk_size = 512;
        // SAFETY: `ptr` was allocated with `bigger_layout`.
        let ptr = unsafe { LargeAlloc.realloc(ptr, bigger_layout, shrunk_size) };
        assert!(!ptr.is_null());
        // SAFETY: First `shrunk_size` bytes are initialized and preserved across shrink.
        let shrunk = unsafe { std::slice::from_raw_parts(ptr, shrunk_size) };
        for (index, &byte) in shrunk.iter().enumerate() {
            assert_eq!(byte, (index % 251) as u8);
        }

        let shrunk_layout = Layout::from_size_align(shrunk_size, 16).unwrap();
        // SAFETY: `ptr` was allocated with `shrunk_layout`.
        unsafe { LargeAlloc.dealloc(ptr, shrunk_layout) };
    }

    #[test]
    fn high_alignment_large_allocation_falls_back_to_system() {
        let layout = Layout::from_size_align(MMAP_THRESHOLD, MIN_OS_PAGE_ALIGN * 2).unwrap();
        // SAFETY: Valid layout exceeding `MIN_OS_PAGE_ALIGN`.
        let ptr = unsafe { LargeAlloc.alloc_zeroed(layout) };
        assert!(!ptr.is_null());
        assert_eq!(ptr as usize % (MIN_OS_PAGE_ALIGN * 2), 0);
        // SAFETY: `ptr` was allocated with `layout`.
        unsafe { LargeAlloc.dealloc(ptr, layout) };
    }
}
