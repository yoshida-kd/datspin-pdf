//! The grain smoothed on the GPU (nlm.wgsl), by Vulkan, which comes with the drivers of the GPUs themselves: nothing is linked, and
//! without it (macOS has none) or when anything goes wrong there, the processor does it (nlm.rs). A dot may differ by one level from the
//! processor's: weights are real numbers here, whole ones there.
use crate::img::Grey;
use ash::vk;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// Rows at a time: Windows takes a GPU away from what keeps it busy for more than two seconds.
const STRIP: usize = 1024;
/// The search and the piece must reach no further than this (AP in the shader).
const APRON: usize = 10;                                       // a picture that is smaller is mirrored more than once: not here
const TILE: u32 = 16;
static SPV: &[u8] = include_bytes!("nlm.spv");
static ON: AtomicBool = AtomicBool::new(false);

type Vk<T> = Result<T, vk::Result>;
struct Gpu { name: String, dev: ash::Device, queue: vk::Queue, pipe: vk::Pipeline, layout: vk::PipelineLayout, set: vk::DescriptorSet, buf: vk::CommandBuffer, fence: vk::Fence, mem: vk::PhysicalDeviceMemoryProperties, most: u64, _instance: ash::Instance, _entry: ash::Entry }
static GPU: OnceLock<Option<Mutex<Gpu>>> = OnceLock::new();

/// Used from now on, if there is one: its name.
pub fn start() -> Option<String> {
    let g = GPU.get_or_init(|| {
        // SAFETY: the system's Vulkan loader, asked as its specification says; what is made lives as long as the program
        unsafe { Gpu::new() }.map(Mutex::new)
    }).as_ref()?;
    ON.store(true, Relaxed);
    Some(g.lock().ok()?.name.clone())
}
pub fn stop() { ON.store(false, Relaxed); }
/// None: not here.
pub fn smooth(g: &Grey, h: f64, template: usize, search: usize) -> Option<Grey> {
    if !ON.load(Relaxed) || !matches!(g.c, 1 | 2) || template > 7 || search / 2 + template / 2 > APRON || g.w.min(g.h) <= APRON { return None; }
    let gpu = GPU.get()?.as_ref()?.lock().ok()?;
    // SAFETY: one at a time, under the lock; every size is that of the buffers made for it
    match unsafe { gpu.run(g, h, template, search) } {
        Ok(o) => o,
        // it is lost, or full: not asked again
        Err(e) => { ON.store(false, Relaxed); eprintln!("GPU: {e}; the processor goes on"); None }
    }
}

struct Buf<'a> { dev: &'a ash::Device, buf: vk::Buffer, mem: vk::DeviceMemory, size: u64 }
// SAFETY: run() waits for the GPU before its buffers go, or gives up on the device
impl Drop for Buf<'_> { fn drop(&mut self) { unsafe { self.dev.destroy_buffer(self.buf, None); self.dev.free_memory(self.mem, None); } } }
impl Gpu {
    unsafe fn new() -> Option<Gpu> {
        let entry = ash::Entry::load().ok()?;
        // without the call the loader is of Vulkan 1.0; the shader needs 1.1
        if entry.try_enumerate_instance_version().ok()?? < vk::API_VERSION_1_1 { return None; }
        let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
        let instance = entry.create_instance(&vk::InstanceCreateInfo::default().application_info(&app), None).ok()?;
        let made = Self::on(&instance);
        let Some((name, dev, queue, pipe, layout, set, buf, fence, mem, most)) = made else { instance.destroy_instance(None); return None };
        Some(Gpu { name, dev, queue, pipe, layout, set, buf, fence, mem, most, _instance: instance, _entry: entry })
    }
    #[allow(clippy::type_complexity)]
    unsafe fn on(instance: &ash::Instance) -> Option<(String, ash::Device, vk::Queue, vk::Pipeline, vk::PipelineLayout, vk::DescriptorSet, vk::CommandBuffer, vk::Fence, vk::PhysicalDeviceMemoryProperties, u64)> {
        // one made of the processor is slower than our own way; for tests it may be asked for
        let soft = std::env::var_os("DATSPIN_GPU_SOFT").is_some();
        let rank = |t| match t { vk::PhysicalDeviceType::DISCRETE_GPU => 0, vk::PhysicalDeviceType::INTEGRATED_GPU => 1, vk::PhysicalDeviceType::VIRTUAL_GPU => 2, _ => 3 };
        let mut l: Vec<_> = instance.enumerate_physical_devices().ok()?.into_iter().filter_map(|d| {
            let p = instance.get_physical_device_properties(d);
            let m = &p.limits;
            let able = p.api_version >= vk::API_VERSION_1_1 && m.max_compute_work_group_invocations >= TILE * TILE && m.max_compute_work_group_size[0] >= TILE && m.max_compute_work_group_size[1] >= TILE && m.max_compute_shared_memory_size >= 16384;
            let family = instance.get_physical_device_queue_family_properties(d).iter().position(|q| q.queue_count > 0 && q.queue_flags.contains(vk::QueueFlags::COMPUTE))? as u32;
            (able && (p.device_type == vk::PhysicalDeviceType::CPU) == soft && (soft || rank(p.device_type) < 3)).then(|| (rank(p.device_type), d, family, p))
        }).collect();
        l.sort_by_key(|d| d.0);
        let (_, d, family, p) = l.into_iter().next()?;
        let queues = [vk::DeviceQueueCreateInfo::default().queue_family_index(family).queue_priorities(&[0.5])];
        let dev = instance.create_device(d, &vk::DeviceCreateInfo::default().queue_create_infos(&queues), None).ok()?;
        let rest = || -> Vk<_> {
            let bind = [0, 1].map(|i| vk::DescriptorSetLayoutBinding::default().binding(i).descriptor_type(vk::DescriptorType::STORAGE_BUFFER).descriptor_count(1).stage_flags(vk::ShaderStageFlags::COMPUTE));
            let sets = [dev.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&bind), None)?];
            let push = [vk::PushConstantRange::default().stage_flags(vk::ShaderStageFlags::COMPUTE).size(36)];
            let layout = dev.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&sets).push_constant_ranges(&push), None)?;
            let code = ash::util::read_spv(&mut std::io::Cursor::new(SPV)).map_err(|_| vk::Result::ERROR_INITIALIZATION_FAILED)?;
            let module = dev.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
            let stage = vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::COMPUTE).module(module).name(c"main");
            let pipe = dev.create_compute_pipelines(vk::PipelineCache::null(), &[vk::ComputePipelineCreateInfo::default().stage(stage).layout(layout)], None).map_err(|e| e.1)?[0];
            dev.destroy_shader_module(module, None);
            let sizes = [vk::DescriptorPoolSize { ty: vk::DescriptorType::STORAGE_BUFFER, descriptor_count: 2 }];
            let pool = dev.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(1).pool_sizes(&sizes), None)?;
            let set = dev.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&sets))?[0];
            let pool = dev.create_command_pool(&vk::CommandPoolCreateInfo::default().queue_family_index(family).flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER), None)?;
            let buf = dev.allocate_command_buffers(&vk::CommandBufferAllocateInfo::default().command_pool(pool).level(vk::CommandBufferLevel::PRIMARY).command_buffer_count(1))?[0];
            Ok((pipe, layout, set, buf, dev.create_fence(&vk::FenceCreateInfo::default(), None)?))
        };
        let Ok((pipe, layout, set, buf, fence)) = rest() else { dev.destroy_device(None); return None };
        let name = p.device_name_as_c_str().map_or("GPU".into(), |n| n.to_string_lossy().into_owned());
        Some((name, dev.clone(), dev.get_device_queue(family, 0), pipe, layout, set, buf, fence, instance.get_physical_device_memory_properties(d), u64::from(p.limits.max_storage_buffer_range)))
    }
    /// wants: the kinds of memory, the best first.
    unsafe fn buffer(&self, size: u64, usage: vk::BufferUsageFlags, wants: &[vk::MemoryPropertyFlags]) -> Vk<Buf<'_>> {
        let buf = self.dev.create_buffer(&vk::BufferCreateInfo::default().size(size).usage(usage), None)?;
        let mut b = Buf { dev: &self.dev, buf, mem: vk::DeviceMemory::null(), size };
        let need = self.dev.get_buffer_memory_requirements(buf);
        let kind = wants.iter().find_map(|w| (0..self.mem.memory_type_count).find(|i| need.memory_type_bits >> i & 1 == 1 && self.mem.memory_types[*i as usize].property_flags.contains(*w))).ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)?;
        b.mem = self.dev.allocate_memory(&vk::MemoryAllocateInfo::default().allocation_size(need.size).memory_type_index(kind), None)?;
        self.dev.bind_buffer_memory(buf, b.mem, 0)?;
        Ok(b)
    }
    /// Ok(None): too large for it.
    unsafe fn run(&self, g: &Grey, h: f64, template: usize, search: usize) -> Vk<Option<Grey>> {
        use vk::{AccessFlags as A, BufferUsageFlags as U, MemoryPropertyFlags as M, PipelineStageFlags as S};
        let (w, hh, c, d) = (g.w, g.h, g.c, &self.dev);
        // rows of whole words
        let stride = w.next_multiple_of(4 / c);
        let row = stride * c;
        let strip = STRIP.min(hh);
        let (all, part) = ((row * hh) as u64, (row * strip) as u64);
        if all > self.most { return Ok(None); }
        let seen = M::HOST_VISIBLE | M::HOST_COHERENT;
        let up = self.buffer(all, U::TRANSFER_SRC, &[seen])?;
        let src = self.buffer(all, U::TRANSFER_DST | U::STORAGE_BUFFER, &[M::DEVICE_LOCAL, M::empty()])?;
        let dst = self.buffer(part, U::TRANSFER_SRC | U::STORAGE_BUFFER, &[M::DEVICE_LOCAL, M::empty()])?;
        let down = self.buffer(part, U::TRANSFER_DST, &[seen | M::HOST_CACHED, seen])?;
        let to = std::slice::from_raw_parts_mut(d.map_memory(up.mem, 0, up.size, vk::MemoryMapFlags::empty())?.cast::<u8>(), row * hh);
        for (t, s) in to.chunks_exact_mut(row).zip(g.px.chunks_exact(w * c)) { t[..w * c].copy_from_slice(s); }
        let from = d.map_memory(down.mem, 0, down.size, vk::MemoryMapFlags::empty())?.cast::<u8>().cast_const();
        let infos = [&src, &dst].map(|b| [vk::DescriptorBufferInfo { buffer: b.buf, offset: 0, range: b.size }]);
        let writes = [0, 1].map(|i| vk::WriteDescriptorSet::default().dst_set(self.set).dst_binding(i as u32).descriptor_type(vk::DescriptorType::STORAGE_BUFFER).buffer_info(&infos[i]));
        d.update_descriptor_sets(&writes, &[]);
        let mut out = Grey::new(w, hh, c);
        for y0 in (0..hh).step_by(strip) {
            let n = strip.min(hh - y0);
            let b = self.buf;
            d.begin_command_buffer(b, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT))?;
            let after = |a: S, wrote: A, z: S, reads: A| d.cmd_pipeline_barrier(b, a, z, vk::DependencyFlags::empty(), &[vk::MemoryBarrier::default().src_access_mask(wrote).dst_access_mask(reads)], &[], &[]);
            if y0 == 0 {
                d.cmd_copy_buffer(b, up.buf, src.buf, &[vk::BufferCopy { src_offset: 0, dst_offset: 0, size: all }]);
                after(S::TRANSFER, A::TRANSFER_WRITE, S::COMPUTE_SHADER, A::SHADER_READ);
            }
            d.cmd_bind_pipeline(b, vk::PipelineBindPoint::COMPUTE, self.pipe);
            d.cmd_bind_descriptor_sets(b, vk::PipelineBindPoint::COMPUTE, self.layout, 0, &[self.set], &[]);
            let p = [w as u32, hh as u32, template as u32, search as u32, ((1. / (h * h)) as f32).to_bits(), y0 as u32, n as u32, stride as u32, c as u32];
            d.cmd_push_constants(b, self.layout, vk::ShaderStageFlags::COMPUTE, 0, &p.map(u32::to_ne_bytes).concat());
            d.cmd_dispatch(b, (stride as u32).div_ceil(TILE), (n as u32).div_ceil(TILE), 1);
            after(S::COMPUTE_SHADER, A::SHADER_WRITE, S::TRANSFER, A::TRANSFER_READ);
            d.cmd_copy_buffer(b, dst.buf, down.buf, &[vk::BufferCopy { src_offset: 0, dst_offset: 0, size: (row * n) as u64 }]);
            after(S::TRANSFER, A::TRANSFER_WRITE, S::HOST, A::HOST_READ);
            d.end_command_buffer(b)?;
            d.reset_fences(&[self.fence])?;
            d.queue_submit(self.queue, &[vk::SubmitInfo::default().command_buffers(&[b])], self.fence)?;
            if let Err(e) = d.wait_for_fences(&[self.fence], true, 60_000_000_000) {
                // it may still be at it: its buffers are not taken from under it
                std::mem::forget((up, src, dst, down));
                return Err(e);
            }
            let got = std::slice::from_raw_parts(from, row * n);
            for (o, r) in out.px[y0 * w * c..].chunks_exact_mut(w * c).zip(got.chunks_exact(row)) { o.copy_from_slice(&r[..w * c]); }
        }
        Ok(Some(out))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// By a GPU made of the processor (Mesa's lavapipe), where there is one: DATSPIN_GPU_SOFT=1 cargo test --release gpu
    #[test]
    fn as_the_processor_does_it() {
        if std::env::var_os("DATSPIN_GPU_SOFT").is_none() { return; }
        println!("{:?}", start().expect("a Vulkan driver"));
        let mut n = 7u32;
        let mut next = || { n = n.wrapping_mul(1_103_515_245).wrapping_add(12345); (n >> 16) as u8 };
        for (w, h, c) in [(11, 12, 1), (17, 40, 2), (331, 1100, 1), (130, 97, 2)] {
            let g = Grey::of(w, h, c, (0..w * h * c).map(|i| if i / 9 % 5 == 0 { next() / 4 } else { 200 + next() / 8 }).collect());
            for (s, t, k) in [(12., 5, 7), (35., 7, 15)] {
                let a = smooth(&g, s, t, k).expect("the GPU");
                stop();
                let b = crate::nlm::smooth(&g, s, t, k);
                ON.store(true, Relaxed);
                let most = a.px.iter().zip(&b.px).map(|(a, b)| a.abs_diff(*b)).max();
                let far = a.px.iter().zip(&b.px).filter(|(a, b)| a != b).count();
                println!("{w} {h} {c} {s}: {far} differ, most {most:?}");
                assert!(most <= Some(1) && far * 50 <= a.px.len() + 50);
            }
        }
        stop();
    }
}
