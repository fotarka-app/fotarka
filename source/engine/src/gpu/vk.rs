//! The little of Vulkan that is needed to calculate on a graphics card. vulkan-1.dll comes with the driver of the card;
//! without it, or with an old card, everything is done by the processor.
#![allow(non_snake_case)]
use std::ffi::{c_char, c_void};
use std::ptr::{null, null_mut};

type Pfn = unsafe extern "system" fn();
type P = *const c_void;

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> Option<Pfn>;
}

macro_rules! functions { ($($name:ident($($t:ty),*) $(-> $r:ty)?;)*) => {
    struct Functions { $($name: unsafe extern "system" fn($($t),*) $(-> $r)?),* }
    impl Functions {
        unsafe fn load(get: impl Fn(*const c_char) -> Option<Pfn>) -> Option<Self> {
            Some(Functions { $($name: std::mem::transmute::<Pfn, unsafe extern "system" fn($($t),*) $(-> $r)?>(get(concat!(stringify!($name), "\0").as_ptr().cast())?)),* })
        }
    }
} }

functions! {
    vkEnumeratePhysicalDevices(usize, *mut u32, *mut usize) -> i32;
    vkGetPhysicalDeviceProperties(usize, *mut c_void);
    vkGetPhysicalDeviceFeatures2(usize, *mut c_void);
    vkGetPhysicalDeviceMemoryProperties(usize, *mut c_void);
    vkGetPhysicalDeviceQueueFamilyProperties(usize, *mut u32, *mut [u32; 6]);
    vkCreateDevice(usize, P, P, *mut usize) -> i32;
    vkGetDeviceQueue(usize, u32, u32, *mut usize);
    vkCreateBuffer(usize, P, P, *mut u64) -> i32;
    vkDestroyBuffer(usize, u64, P);
    vkGetBufferMemoryRequirements(usize, u64, *mut [u64; 3]);
    vkAllocateMemory(usize, P, P, *mut u64) -> i32;
    vkFreeMemory(usize, u64, P);
    vkBindBufferMemory(usize, u64, u64, u64) -> i32;
    vkMapMemory(usize, u64, u64, u64, u32, *mut *mut c_void) -> i32;
    vkCreateDescriptorSetLayout(usize, P, P, *mut u64) -> i32;
    vkCreatePipelineLayout(usize, P, P, *mut u64) -> i32;
    vkCreateShaderModule(usize, P, P, *mut u64) -> i32;
    vkDestroyShaderModule(usize, u64, P);
    vkCreateComputePipelines(usize, u64, u32, P, P, *mut u64) -> i32;
    vkCreateDescriptorPool(usize, P, P, *mut u64) -> i32;
    vkAllocateDescriptorSets(usize, P, *mut u64) -> i32;
    vkUpdateDescriptorSets(usize, u32, P, u32, P);
    vkCreateCommandPool(usize, P, P, *mut u64) -> i32;
    vkAllocateCommandBuffers(usize, P, *mut usize) -> i32;
    vkBeginCommandBuffer(usize, P) -> i32;
    vkEndCommandBuffer(usize) -> i32;
    vkCmdBindPipeline(usize, u32, u64);
    vkCmdBindDescriptorSets(usize, u32, u64, u32, u32, *const u64, u32, P);
    vkCmdPushConstants(usize, u64, u32, u32, u32, P);
    vkCmdDispatch(usize, u32, u32, u32);
    vkCmdPipelineBarrier(usize, u32, u32, u32, u32, P, u32, P, u32, P);
    vkCmdCopyBuffer(usize, u64, u64, u32, P);
    vkCmdFillBuffer(usize, u64, u64, u64, u32);
    vkCreateFence(usize, P, P, *mut u64) -> i32;
    vkResetFences(usize, u32, *const u64) -> i32;
    vkWaitForFences(usize, u32, *const u64, u32, u64) -> i32;
    vkQueueSubmit(usize, u32, P, u64) -> i32;
}

#[repr(C)] struct DeviceQueueInfo { kind: i32, next: P, flags: u32, family: u32, count: u32, priorities: *const f32 }
#[repr(C)] struct DeviceInfo { kind: i32, next: P, flags: u32, queues: u32, queue: *const DeviceQueueInfo, layers: u32, layer: P, extensions: u32, extension: P, features: P }
#[repr(C)] struct Application { kind: i32, next: P, name: P, version: u32, engine: P, engine_version: u32, api: u32 }
#[repr(C)] struct InstanceInfo { kind: i32, next: P, flags: u32, app: *const Application, layers: u32, layer: P, extensions: u32, extension: P }
#[repr(C)] struct BufferInfo { kind: i32, next: P, flags: u32, size: u64, usage: u32, sharing: u32, families: u32, family: P }
#[repr(C)] struct MemoryInfo { kind: i32, next: P, size: u64, which: u32 }
#[repr(C)] struct Binding { binding: u32, kind: u32, count: u32, stages: u32, samplers: P }
#[repr(C)] struct SetLayoutInfo { kind: i32, next: P, flags: u32, count: u32, bindings: *const Binding }
#[repr(C)] struct Range { stages: u32, offset: u32, size: u32 }
#[repr(C)] struct LayoutInfo { kind: i32, next: P, flags: u32, sets: u32, set: *const u64, ranges: u32, range: *const Range }
#[repr(C)] struct ModuleInfo { kind: i32, next: P, flags: u32, size: usize, code: *const u32 }
#[repr(C)] struct StageInfo { kind: i32, next: P, flags: u32, stage: u32, module: u64, name: P, special: P }
#[repr(C)] struct PipelineInfo { kind: i32, next: P, flags: u32, stage: StageInfo, layout: u64, base: u64, index: i32 }
#[repr(C)] struct PoolSize { kind: u32, count: u32 }
#[repr(C)] struct PoolInfo { kind: i32, next: P, flags: u32, sets: u32, sizes: u32, size: *const PoolSize }
#[repr(C)] struct SetInfo { kind: i32, next: P, pool: u64, count: u32, layouts: *const u64 }
#[repr(C)] struct BufferPlace { buffer: u64, offset: u64, range: u64 }
#[repr(C)] struct WriteSet { kind: i32, next: P, set: u64, binding: u32, element: u32, count: u32, what: u32, image: P, buffer: *const BufferPlace, view: P }
#[repr(C)] struct CommandPoolInfo { kind: i32, next: P, flags: u32, family: u32 }
#[repr(C)] struct CommandInfo { kind: i32, next: P, pool: u64, level: u32, count: u32 }
#[repr(C)] struct BeginInfo { kind: i32, next: P, flags: u32, inherit: P }
#[repr(C)] struct Submit { kind: i32, next: P, waits: u32, wait: P, stages: P, commands: u32, command: *const usize, signals: u32, signal: P }
#[repr(C)] struct Simple { kind: i32, next: P, flags: u32 }
#[repr(C)] struct Barrier { kind: i32, next: P, from: u32, to: u32 }
#[repr(C)] struct Small { kind: i32, next: *mut c_void, on: [u32; 4] } // 16-bit storage: the first is for storage buffers
#[repr(C)] struct Features { kind: i32, next: *mut c_void, on: [u32; 55] }
#[repr(C, align(8))] struct Bytes([u8; 1024]);

pub const BINDINGS: usize = 16;
pub const NUMBERS: usize = 12;

/// Memory of the card, or memory that both the card and the processor can use (then `at` is where).
pub struct Buffer { handle: u64, memory: u64, pub size: u64, at: *mut u8 }
unsafe impl Send for Buffer {}

impl Buffer {
    /// The first `n` numbers in it, for the processor.
    pub fn slice<T: Copy>(&mut self, n: usize) -> &mut [T] {
        assert!(!self.at.is_null() && n * std::mem::size_of::<T>() <= self.size as usize);
        // SAFETY: the memory is mapped as long as the buffer lives, its size was checked, and any bytes are valid numbers.
        unsafe { std::slice::from_raw_parts_mut(self.at.cast(), n) }
    }
}

pub struct Card {
    f: Functions, device: usize, queue: usize, layout: u64, set: u64, command: usize, fence: u64,
    memory: Vec<(u32, u32)>, heaps: Vec<(u64, u32)>,
    pub shared: bool, pub largest: u64, pipelines: Vec<u64>, pub lost: bool,
}
unsafe impl Send for Card {}

fn ok(r: i32) -> Option<()> { (r == 0).then_some(()) }

/// A card that can do the work.
pub struct Found { place: usize, pub name: String, rank: u32, kind: u32, largest: u64 }
impl Found {
    /// Is it a part of the processor, with the same memory?
    pub fn shared(&self) -> bool { self.kind == 1 }
}

/// Vulkan, and the cards of this computer, as the driver tells them.
unsafe fn instance() -> Option<(Functions, Vec<Found>)> {
    // Screen recorders and similar programs put themselves between every program and the card. Nothing is shown on the
    // screen here, so they have nothing to do, and one of them that stands still would stop the work. These are the switches
    // that Vulkan (since 1.3.234) and OBS have for this. Somebody who set the first one has a reason.
    static ALONE: std::sync::Once = std::sync::Once::new();
    ALONE.call_once(|| if std::env::var_os("VK_LOADER_LAYERS_DISABLE").is_none() {
        // SAFETY: on Windows, any thread may change them at any time.
        unsafe { std::env::set_var("VK_LOADER_LAYERS_DISABLE", "~implicit~"); std::env::set_var("DISABLE_VULKAN_OBS_CAPTURE", "1") }
    });
    hang("list");
    unsafe {
        let name: Vec<u16> = "vulkan-1.dll\0".encode_utf16().collect();
        let dll = LoadLibraryExW(name.as_ptr(), null_mut(), 0x800); // only from the folder of Windows
        if dll.is_null() { return None }
        let get: unsafe extern "system" fn(usize, *const c_char) -> Option<Pfn> = std::mem::transmute(GetProcAddress(dll, c"vkGetInstanceProcAddr".as_ptr())?);
        let create: unsafe extern "system" fn(P, P, *mut usize) -> i32 = std::mem::transmute(get(0, c"vkCreateInstance".as_ptr())?);
        let app = Application { kind: 0, next: null(), name: c"Fotarka".as_ptr().cast(), version: 1, engine: null(), engine_version: 0, api: 1 << 22 | 1 << 12 };
        let info = InstanceInfo { kind: 1, next: null(), flags: 0, app: &app, layers: 0, layer: null(), extensions: 0, extension: null() };
        let mut instance = 0;
        ok(create((&raw const info).cast(), null(), &mut instance))?;
        let f = Functions::load(|n| get(instance, n))?;
        let mut n = 16;
        let mut all = [0usize; 16];
        if (f.vkEnumeratePhysicalDevices)(instance, &mut n, all.as_mut_ptr()) < 0 { return None }
        let mut found: Vec<Found> = Vec::new();
        for &place in &all[..n as usize] {
            let mut b = Bytes([0; 1024]);
            (f.vkGetPhysicalDeviceProperties)(place, b.0.as_mut_ptr().cast());
            let u = |at: usize| u32::from_le_bytes(b.0[at..at + 4].try_into().unwrap());
            let mut name = String::from_utf8_lossy(&b.0[20..276]).split('\0').next().unwrap_or("").replace([';', '\t'], " ");
            let mut small = Small { kind: 1000083000, next: null_mut(), on: [0; 4] };
            let mut feats = Features { kind: 1000059000, next: (&raw mut small).cast(), on: [0; 55] };
            if u(0) < 1 << 22 | 1 << 12 { continue }
            (f.vkGetPhysicalDeviceFeatures2)(place, (&raw mut feats).cast());
            let rank = match u(16) { 2 => 3, 1 => 2, 3 => 1, _ => 0 };
            // (Windows can offer every card a second time, through Direct3D.)
            if small.on[0] == 0 || rank == 0 || name.starts_with("Microsoft Direct3D12") { continue }
            let same = found.iter().filter(|f| f.name == name || f.name.starts_with(&format!("{name} ("))).count();
            if same > 0 { name += &format!(" ({})", same + 1) }
            found.push(Found { place, name, rank, kind: u(16), largest: u(296 + 28) as u64 });
        }
        found.sort_by_key(|f| std::cmp::Reverse(f.rank)); // a card of its own is better than one that is part of the processor
        Some((f, found))
    }
}

/// For tests: a driver that never answers.
fn hang(at: &str) { while std::env::var("FOTARKA_GPU_HANG").is_ok_and(|h| h == at) { std::thread::sleep(std::time::Duration::from_secs(1)) } }

/// Does something with a driver, but doesn't wait longer than this many seconds for it. A driver that stands still can't be
/// stopped: its thread is left alone, and the card counts as one that doesn't work.
pub fn within<T: Send + 'static>(seconds: u64, f: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || tell.send(std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok().flatten()));
    told.recv_timeout(std::time::Duration::from_secs(seconds)).ok().flatten()
}

/// The cards of this computer, the best one first.
pub fn cards() -> Vec<Found> {
    // SAFETY: the structures are those of the Vulkan standard, and live as long as the calls that use them.
    within(15, || unsafe { instance() }.map(|i| i.1)).unwrap_or_default()
}

impl Card {
    /// Gets the card with this name ready.
    pub fn open(name: &str, programs: &[&[u8]]) -> Option<Card> {
        // SAFETY: as in `cards`.
        unsafe {
            let (f, found) = instance()?;
            hang("open");
            let Found { place: p, kind, largest, .. } = found.into_iter().find(|f| f.name == name)?;
            let mut n = 16;
            let mut families = [[0u32; 6]; 16];
            (f.vkGetPhysicalDeviceQueueFamilyProperties)(p, &mut n, families.as_mut_ptr());
            // Preferably a queue that only calculates, so that the screen stays smooth.
            let family = (0..n as usize).filter(|&k| families[k][0] & 2 != 0 && families[k][1] > 0).min_by_key(|&k| families[k][0] & 1)? as u32;
            let mut b = Bytes([0; 1024]);
            (f.vkGetPhysicalDeviceMemoryProperties)(p, b.0.as_mut_ptr().cast());
            let u = |at: usize| u32::from_le_bytes(b.0[at..at + 4].try_into().unwrap());
            let memory = (0..u(0) as usize).map(|k| (u(4 + 8 * k), u(8 + 8 * k))).collect();
            let heaps = (0..u(260) as usize).map(|k| (u(264 + 16 * k) as u64 | (u(268 + 16 * k) as u64) << 32, u(272 + 16 * k))).collect();
            let low = 0.3f32;
            let queue = DeviceQueueInfo { kind: 2, next: null(), flags: 0, family, count: 1, priorities: &low };
            let small = Small { kind: 1000083000, next: null_mut(), on: [1, 0, 0, 0] };
            let mut safe = [0u32; 55]; // VkPhysicalDeviceFeatures: robustBufferAccess, which every card has. A damaged file never reads outside of its buffers.
            safe[0] = 1;
            let info = DeviceInfo { kind: 3, next: (&raw const small).cast(), flags: 0, queues: 1, queue: &queue, layers: 0, layer: null(), extensions: 0, extension: null(), features: (&raw const safe).cast() };
            let mut device = 0;
            ok((f.vkCreateDevice)(p, (&raw const info).cast(), null(), &mut device))?;
            let mut queue = 0;
            (f.vkGetDeviceQueue)(device, family, 0, &mut queue);
            let bindings: Vec<_> = (0..BINDINGS as u32).map(|k| Binding { binding: k, kind: 7, count: 1, stages: 32, samplers: null() }).collect();
            let info = SetLayoutInfo { kind: 32, next: null(), flags: 0, count: BINDINGS as u32, bindings: bindings.as_ptr() };
            let mut set_layout = 0;
            ok((f.vkCreateDescriptorSetLayout)(device, (&raw const info).cast(), null(), &mut set_layout))?;
            let range = Range { stages: 32, offset: 0, size: 4 * NUMBERS as u32 };
            let info = LayoutInfo { kind: 30, next: null(), flags: 0, sets: 1, set: &set_layout, ranges: 1, range: &range };
            let mut layout = 0;
            ok((f.vkCreatePipelineLayout)(device, (&raw const info).cast(), null(), &mut layout))?;
            let size = PoolSize { kind: 7, count: BINDINGS as u32 };
            let info = PoolInfo { kind: 33, next: null(), flags: 0, sets: 1, sizes: 1, size: &size };
            let mut pool = 0;
            ok((f.vkCreateDescriptorPool)(device, (&raw const info).cast(), null(), &mut pool))?;
            let info = SetInfo { kind: 34, next: null(), pool, count: 1, layouts: &set_layout };
            let mut set = 0;
            ok((f.vkAllocateDescriptorSets)(device, (&raw const info).cast(), &mut set))?;
            let info = CommandPoolInfo { kind: 39, next: null(), flags: 2, family };
            let mut commands = 0;
            ok((f.vkCreateCommandPool)(device, (&raw const info).cast(), null(), &mut commands))?;
            let info = CommandInfo { kind: 40, next: null(), pool: commands, level: 0, count: 1 };
            let mut command = 0;
            ok((f.vkAllocateCommandBuffers)(device, (&raw const info).cast(), &mut command))?;
            let mut fence = 0;
            let simple = Simple { kind: 8, next: null(), flags: 0 };
            ok((f.vkCreateFence)(device, (&raw const simple).cast(), null(), &mut fence))?;
            // All programs at once: the driver translates them for this card, on several threads.
            let (create, module, drop) = (f.vkCreateComputePipelines, f.vkCreateShaderModule, f.vkDestroyShaderModule);
            let pipelines = std::thread::scope(|s| {
                let all: Vec<_> = programs.iter().map(|code| s.spawn(move || {
                    let words: Vec<u32> = code.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
                    let info = ModuleInfo { kind: 16, next: null(), flags: 0, size: words.len() * 4, code: words.as_ptr() };
                    let (mut m, mut p) = (0, 0);
                    ok(module(device, (&raw const info).cast(), null(), &mut m))?;
                    let stage = StageInfo { kind: 18, next: null(), flags: 0, stage: 32, module: m, name: c"main".as_ptr().cast(), special: null() };
                    let info = PipelineInfo { kind: 29, next: null(), flags: 0, stage, layout, base: 0, index: -1 };
                    let r = create(device, 0, 1, (&raw const info).cast(), null(), &mut p);
                    drop(device, m, null());
                    ok(r).map(|_| p)
                })).collect();
                all.into_iter().map(|h| h.join().ok().flatten()).collect::<Option<Vec<_>>>()
            })?;
            Some(Card { f, device, queue, layout, set, command, fence, memory, heaps, shared: kind == 1, largest, pipelines, lost: false })
        }
    }

    /// Memory of the card itself, in all.
    pub fn memory(&self) -> u64 { self.heaps.iter().filter(|h| h.1 & 1 == 1).map(|h| h.0).max().unwrap_or(0) }

    /// `near`: memory that the processor can use as well. `read`: it will mostly read there.
    pub fn buffer(&self, size: u64, near: bool, read: bool) -> Option<Buffer> {
        let size = size.max(16).next_multiple_of(16);
        // SAFETY: as in `open`.
        unsafe {
            let info = BufferInfo { kind: 12, next: null(), flags: 0, size, usage: 1 | 2 | 32, sharing: 0, families: 0, family: null() };
            let mut b = Buffer { handle: 0, memory: 0, size, at: null_mut() };
            ok((self.f.vkCreateBuffer)(self.device, (&raw const info).cast(), null(), &mut b.handle))?;
            let mut need = [0u64; 3];
            (self.f.vkGetBufferMemoryRequirements)(self.device, b.handle, &mut need);
            // 1: on the card, 2: visible to the processor, 4: at once, 8: quick to read
            let lists: &[u32] = if !near { &[1, 0] } else if read { &[2 | 4 | 8, 2 | 4] } else { &[2 | 4] };
            for wanted in lists {
                for (k, &(kind, _)) in self.memory.iter().enumerate() {
                    if need[2] >> k & 1 == 0 || kind & wanted != *wanted || near && kind & 1 == 1 && !self.shared { continue }
                    let info = MemoryInfo { kind: 5, next: null(), size: need[0], which: k as u32 };
                    if (self.f.vkAllocateMemory)(self.device, (&raw const info).cast(), null(), &mut b.memory) != 0 { b.memory = 0; continue }
                    let mut at = null_mut();
                    if ok((self.f.vkBindBufferMemory)(self.device, b.handle, b.memory, 0)).is_none() || near && ok((self.f.vkMapMemory)(self.device, b.memory, 0, u64::MAX, 0, &mut at)).is_none() { break }
                    b.at = at.cast();
                    return Some(b);
                }
            }
            self.free(b);
            None
        }
    }
    pub fn free(&self, b: Buffer) {
        // SAFETY: nothing is running when buffers are given up, because `run` waits.
        unsafe { (self.f.vkDestroyBuffer)(self.device, b.handle, null()); if b.memory != 0 { (self.f.vkFreeMemory)(self.device, b.memory, null()) } }
    }
    /// Says which buffers the programs use.
    pub fn bind(&self, buffers: &[&Buffer; BINDINGS]) {
        let places: Vec<_> = buffers.iter().map(|b| BufferPlace { buffer: b.handle, offset: 0, range: u64::MAX }).collect();
        let writes: Vec<_> = places.iter().enumerate().map(|(k, p)| WriteSet { kind: 35, next: null(), set: self.set, binding: k as u32, element: 0, count: 1, what: 7, image: null(), buffer: p, view: null() }).collect();
        // SAFETY: as in `open`; nothing is running now.
        unsafe { (self.f.vkUpdateDescriptorSets)(self.device, writes.len() as u32, writes.as_ptr().cast(), 0, null()) }
    }
    /// Does everything that `f` says, and waits for the end. None if the card does not answer.
    pub fn run(&mut self, f: impl FnOnce(&Work)) -> Option<()> {
        if self.lost { return None }
        self.lost = true;
        // SAFETY: as in `open`. One thread at a time has the card, and it waits until the work is done.
        unsafe {
            let begin = BeginInfo { kind: 42, next: null(), flags: 1, inherit: null() };
            ok((self.f.vkBeginCommandBuffer)(self.command, (&raw const begin).cast()))?;
            (self.f.vkCmdBindDescriptorSets)(self.command, 1, self.layout, 0, 1, &self.set, 0, null());
            let w = Work { c: self };
            w.wait();
            f(&w);
            w.wait();
            ok((self.f.vkEndCommandBuffer)(self.command))?;
            let info = Submit { kind: 4, next: null(), waits: 0, wait: null(), stages: null(), commands: 1, command: &self.command, signals: 0, signal: null() };
            ok((self.f.vkResetFences)(self.device, 1, &self.fence))?;
            ok((self.f.vkQueueSubmit)(self.queue, 1, (&raw const info).cast(), self.fence))?;
            ok((self.f.vkWaitForFences)(self.device, 1, &self.fence, 1, 60_000_000_000))?;
        }
        self.lost = false;
        Some(())
    }
}

/// What the card has to do, one after the other.
pub struct Work<'a> { c: &'a Card }

impl Work<'_> {
    /// Starts a program with these numbers, in groups.
    pub fn start(&self, program: usize, numbers: &[i32; NUMBERS], x: usize, y: usize) {
        if x == 0 || y == 0 { return }
        assert!(x < 65536 && y < 65536);
        let c = self.c;
        // SAFETY: as in `open`.
        unsafe {
            (c.f.vkCmdBindPipeline)(c.command, 1, c.pipelines[program]);
            (c.f.vkCmdPushConstants)(c.command, c.layout, 32, 0, 4 * NUMBERS as u32, numbers.as_ptr().cast());
            (c.f.vkCmdDispatch)(c.command, x as u32, y as u32, 1);
        }
    }
    /// Everything before this is finished before anything after it begins.
    pub fn wait(&self) {
        let b = Barrier { kind: 46, next: null(), from: 0x40 | 0x1000 | 0x4000, to: 0x20 | 0x40 | 0x800 | 0x1000 | 0x2000 };
        // SAFETY: as in `open`. (Programs, copies and the processor.)
        unsafe { (self.c.f.vkCmdPipelineBarrier)(self.c.command, 0x800 | 0x1000 | 0x4000, 0x800 | 0x1000 | 0x4000, 0, 1, (&raw const b).cast(), 0, null(), 0, null()) }
    }
    pub fn copy(&self, from: &Buffer, to: &Buffer, bytes: u64) {
        assert!(bytes <= from.size && bytes <= to.size);
        if bytes == 0 { return }
        // SAFETY: as in `open`.
        unsafe { (self.c.f.vkCmdCopyBuffer)(self.c.command, from.handle, to.handle, 1, [0u64, 0, bytes].as_ptr().cast()) }
    }
    pub fn clear(&self, b: &Buffer, bytes: u64) {
        assert!(bytes <= b.size && bytes % 4 == 0);
        // SAFETY: as in `open`.
        unsafe { (self.c.f.vkCmdFillBuffer)(self.c.command, b.handle, 0, bytes, 0) }
    }
}
