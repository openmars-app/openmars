//! Bounded uploads for large rigid batches. Keep the original draws visible
//! until the replacement's complete vertex and index buffers are resident.
use bevy::{
    asset::RenderAssetUsages,
    camera::primitives::MeshAabb,
    ecs::system::SystemState,
    mesh::{Indices, VertexAttributeValues},
    prelude::*,
    render::{
        RenderApp,
        mesh::{
            RenderMesh, RenderMeshBufferInfo,
            allocator::{
                ElementClass, ElementLayout, MeshAllocationKey, MeshAllocator, MeshSlabId,
                MeshSlabItem,
            },
        },
        render_asset::{RenderAsset, RenderAssets},
        render_resource::{
            Buffer, BufferUsages, CommandEncoderDescriptor, IndexFormat, VertexFormat,
        },
        renderer::{RenderDevice, RenderQueue},
        slab_allocator::{Slab, SlabItemLayout},
    },
};
use std::collections::{HashSet, VecDeque};
const STREAM_THRESHOLD: usize = 64 * 1024;
const CHUNK_BYTES: usize = 256 * 1024;
const COPY_CHUNK_BYTES: usize = 1024 * 1024;
const BYTES_PER_FRAME: usize = 2 * 1024 * 1024;
const UPLOAD_SECONDS: f64 = 0.0005;
const RETIRE_MESHES_PER_FRAME: usize = 4;
const RETIRE_SECONDS: f64 = 0.00025;
const POOL_BYTES: u64 = 256 * 1024 * 1024;
const POOL_BUFFERS: usize = 256;
#[derive(Resource, Default)]
struct BufferPool {
    slabs: VecDeque<(MeshSlabId, Slab<MeshSlabItem>)>,
    bytes: u64,
    hits: u64,
    misses: u64,
}
impl BufferPool {
    fn take(
        &mut self,
        layout: ElementLayout,
        bytes: u64,
    ) -> Option<(MeshSlabId, Slab<MeshSlabItem>)> {
        let index = self
            .slabs
            .iter()
            .enumerate()
            .filter(|(_, (_, slab))| {
                *slab.element_layout() == layout
                    && slab.buffer_size() >= bytes
                    && slab.buffer_size() <= bytes.saturating_mul(2)
            })
            .min_by_key(|(_, (_, slab))| slab.buffer_size())
            .map(|(index, _)| index);
        if let Some(index) = index {
            let entry = self.slabs.remove(index).unwrap();
            self.bytes -= entry.1.buffer_size();
            self.hits += 1;
            Some(entry)
        } else {
            self.misses += 1;
            None
        }
    }
    fn put(&mut self, entry: (MeshSlabId, Slab<MeshSlabItem>)) {
        let bytes = entry.1.buffer_size();
        if bytes == 0 || bytes > POOL_BYTES {
            if let Some(buffer) = entry.1.buffer() {
                buffer.destroy();
            }
            return;
        }
        while self.bytes + bytes > POOL_BYTES || self.slabs.len() >= POOL_BUFFERS {
            let (_, slab) = self.slabs.pop_front().unwrap();
            self.bytes -= slab.buffer_size();
            if let Some(buffer) = slab.buffer() {
                buffer.destroy();
            }
        }
        self.bytes += bytes;
        self.slabs.push_back(entry);
    }
}
impl Drop for BufferPool {
    fn drop(&mut self) {
        for (_, slab) in &self.slabs {
            if let Some(buffer) = slab.buffer() {
                buffer.destroy();
            }
        }
    }
}
fn buffer_capacity(bytes: u64, limit: u64) -> Result<u64, String> {
    if bytes == 0 || bytes > limit {
        return Err("Rigid batch exceeds the device buffer limit".into());
    }
    let capacity = bytes
        .checked_next_power_of_two()
        .unwrap_or(limit)
        .min(limit)
        / 4
        * 4;
    if capacity < bytes {
        return Err("Rigid batch exceeds the aligned device buffer limit".into());
    }
    Ok(capacity)
}
pub fn pool_stats(app: &App) -> serde_json::Value {
    let pool = app.sub_app(RenderApp).world().get_resource::<BufferPool>();
    serde_json::json!({"bytes":pool.map_or(0,|p|p.bytes),"limit":POOL_BYTES,"buffers":pool.map_or(0,|p|p.slabs.len()),"hits":pool.map_or(0,|p|p.hits),"misses":pool.map_or(0,|p|p.misses)})
}
#[derive(Resource, Default)]
struct Uploads {
    jobs: VecDeque<Job>,
    owned: HashSet<AssetId<Mesh>>,
    retired: VecDeque<Handle<Mesh>>,
}
struct Job {
    id: AssetId<Mesh>,
    header: Option<Mesh>,
    vertex_count: u32,
    vertex_bytes: usize,
    stride: usize,
    indices: RenderMeshBufferInfo,
    center: Vec3,
    resident: Option<Resident>,
    index_plane: bool,
    offset: usize,
    prefix: Option<Prefix>,
}
struct Prefix {
    id: AssetId<Mesh>,
    vertex_bytes: usize,
    index_bytes: usize,
}
struct Resident {
    new_buffers: bool,
    mesh: RenderMesh,
    vertex: Buffer,
    vertex_offset: u64,
    index: Option<(Buffer, u64)>,
}
fn header(mesh: &Mesh) -> Result<Mesh, String> {
    if mesh.has_morph_targets() {
        return Err("Rigid batch contains morph targets".into());
    }
    let mut result = Mesh::new(mesh.primitive_topology(), RenderAssetUsages::MAIN_WORLD);
    for (attribute, values) in mesh.attributes() {
        let value = match values {
            VertexAttributeValues::Float32(v) => VertexAttributeValues::Float32(v[..1].to_vec()),
            VertexAttributeValues::Float32x2(v) => {
                VertexAttributeValues::Float32x2(v[..1].to_vec())
            }
            VertexAttributeValues::Float32x3(v) => {
                VertexAttributeValues::Float32x3(v[..1].to_vec())
            }
            VertexAttributeValues::Float32x4(v) => {
                VertexAttributeValues::Float32x4(v[..1].to_vec())
            }
            _ => return Err("Unsupported rigid batch vertex format".into()),
        };
        result.insert_attribute(*attribute, value);
    }
    if let Some(indices) = mesh.indices() {
        result.insert_indices(match indices {
            Indices::U16(_) => Indices::U16(vec![0]),
            Indices::U32(_) => Indices::U32(vec![0]),
        });
    }
    Ok(result)
}
fn index_format(mesh: &Mesh) -> Option<IndexFormat> {
    mesh.indices().map(|indices| match indices {
        Indices::U16(_) => IndexFormat::Uint16,
        Indices::U32(_) => IndexFormat::Uint32,
    })
}
pub fn add_with_prefix(
    world: &mut World,
    mut mesh: Mesh,
    prefix: Option<&Handle<Mesh>>,
    center: Option<Vec3>,
) -> Result<Handle<Mesh>, String> {
    let vertex_bytes = mesh.get_vertex_buffer_size();
    let index_bytes = mesh.get_index_buffer_bytes().map_or(0, <[_]>::len);
    if vertex_bytes + index_bytes <= STREAM_THRESHOLD {
        return Ok(world.resource_mut::<Assets<Mesh>>().add(mesh));
    }
    let vertex_count = mesh.count_vertices() as u32;
    let header = header(&mesh)?;
    let indices = mesh
        .indices()
        .map_or(RenderMeshBufferInfo::NonIndexed, |i| {
            RenderMeshBufferInfo::Indexed {
                count: i.len() as u32,
                index_format: match i {
                    Indices::U16(_) => IndexFormat::Uint16,
                    Indices::U32(_) => IndexFormat::Uint32,
                },
            }
        });
    let center = center.unwrap_or_else(|| mesh.get_aabb().map_or(Vec3::ZERO, |a| a.center.into()));
    let prefix = prefix.and_then(|handle| {
        let source = world.resource::<Assets<Mesh>>().get(handle)?;
        Some(Prefix {
            id: handle.id(),
            vertex_bytes: source.get_vertex_buffer_size(),
            // Appending can promote U16 indices to U32. Those indices need a
            // fresh upload; vertex data can still be copied without conversion.
            index_bytes: if index_format(source) == index_format(&mesh) {
                source.get_index_buffer_bytes().map_or(0, <[_]>::len) / 4 * 4
            } else {
                0
            },
        })
    });
    mesh.asset_usage = RenderAssetUsages::MAIN_WORLD;
    let handle = world.resource_mut::<Assets<Mesh>>().add(mesh);
    world.init_resource::<Uploads>();
    world.resource_mut::<Uploads>().owned.insert(handle.id());
    world.resource_mut::<Uploads>().jobs.push_back(Job {
        id: handle.id(),
        header: Some(header),
        vertex_count,
        vertex_bytes,
        stride: vertex_bytes / vertex_count as usize,
        indices,
        center,
        resident: None,
        index_plane: false,
        offset: 0,
        prefix,
    });
    Ok(handle)
}
pub fn retire(world: &mut World, mesh: Handle<Mesh>) {
    if let Some(mut uploads) = world.get_resource_mut::<Uploads>()
        && uploads.owned.remove(&mesh.id())
    {
        // Hold the source handle until its dedicated buffers are freed. Asset
        // events must not deallocate the whole retired board in the meantime.
        uploads.retired.push_back(mesh);
    } else {
        world.resource_mut::<Assets<Mesh>>().remove(mesh.id());
    }
}
fn element(
    allocator: &MeshAllocator,
    pool: &BufferPool,
    class: ElementClass,
    size: u64,
) -> Result<ElementLayout, String> {
    allocator
        .slabs
        .values()
        .chain(pool.slabs.iter().map(|(_, slab)| slab))
        .find(|slab| slab.element_class() == class && slab.element_layout().size() == size)
        .map(|slab| *slab.element_layout())
        .ok_or_else(|| "Missing resident rigid batch vertex layout".into())
}
fn allocate(job: &mut Job, render: &mut World) -> Result<Resident, String> {
    render.init_resource::<BufferPool>();
    render.resource_scope(|world, mut pool: Mut<BufferPool>| allocate_pooled(job, world, &mut pool))
}
fn allocate_pooled(
    job: &mut Job,
    render: &mut World,
    pool: &mut BufferPool,
) -> Result<Resident, String> {
    let misses = pool.misses;
    let mut mesh = {
        let mut state = SystemState::<<RenderMesh as RenderAsset>::Param>::new(render);
        let mut params = state
            .get_mut(render)
            .map_err(|_| "Missing rigid batch preparation resources")?;
        RenderMesh::prepare_asset(job.header.take().unwrap(), job.id, &mut params, None)
            .map_err(|_| "Failed to prepare rigid batch layout")?
    };
    mesh.vertex_count = job.vertex_count;
    mesh.buffer_info = job.indices.clone();
    mesh.aabb_center = job.center;
    let device = render.resource::<RenderDevice>().clone();
    let mut allocator = render.resource_mut::<MeshAllocator>();
    let vertex = element(&allocator, pool, ElementClass::Vertex, job.stride as u64)?;
    let index = match job.indices {
        RenderMeshBufferInfo::Indexed {
            count,
            index_format,
        } => {
            let stride = if index_format == IndexFormat::Uint16 {
                2
            } else {
                4
            };
            Some((
                element(&allocator, pool, ElementClass::Index, stride)?,
                count as u64 * stride,
            ))
        }
        RenderMeshBufferInfo::NonIndexed => None,
    };
    // Dedicated unmapped buffers preserve WebGL2's zero base vertex and cannot
    // move underneath a pending transfer when unrelated meshes are uploaded.
    for (class, layout, bytes) in [(ElementClass::Vertex, vertex, job.vertex_bytes as u64)]
        .into_iter()
        .chain(index.map(|(layout, bytes)| (ElementClass::Index, layout, bytes)))
    {
        let bytes = bytes.next_multiple_of(4);
        let key = MeshAllocationKey::new(job.id, class);
        if let Some((id, slab)) = pool.take(layout, bytes) {
            let mut stage = allocator.stage_deallocation();
            stage.free(&key);
            stage.commit();
            assert!(allocator.slabs.insert(id, slab).is_none());
            allocator.key_to_slab.insert(key, id);
        } else {
            let capacity = buffer_capacity(bytes, device.limits().max_buffer_size)?;
            allocator.allocate_uninitialized_large(&key, capacity, layout, &device);
        }
    }
    let v = allocator
        .mesh_vertex_slice(&job.id)
        .ok_or("Missing streamed vertex allocation")?;
    #[cfg(feature = "webgl2")]
    if v.range.start != 0 {
        return Err("Streamed WebGL2 batch has a nonzero base vertex".into());
    }
    let vertex = v.buffer.clone();
    let vertex_offset = u64::from(v.range.start) * job.stride as u64;
    let index = if let Some((layout, _)) = index {
        let i = allocator
            .mesh_index_slice(&job.id)
            .ok_or("Missing streamed index allocation")?;
        Some((i.buffer.clone(), u64::from(i.range.start) * layout.size()))
    } else {
        None
    };
    Ok(Resident {
        new_buffers: pool.misses > misses,
        mesh,
        vertex,
        vertex_offset,
        index,
    })
}
fn prefix_chunk(prefix: usize, offset: usize, budget: usize) -> usize {
    prefix
        .saturating_sub(offset)
        .min(budget)
        .min(COPY_CHUNK_BYTES)
        / 4
        * 4
}
fn copy_prefix(job: &Job, render: &World, budget: usize) -> Result<usize, String> {
    let Some(prefix) = &job.prefix else {
        return Ok(0);
    };
    let prefix_bytes = if job.index_plane {
        prefix.index_bytes
    } else {
        prefix.vertex_bytes
    };
    let bytes = prefix_chunk(prefix_bytes, job.offset, budget);
    if bytes == 0 {
        return Ok(0);
    }
    let allocator = render.resource::<MeshAllocator>();
    let resident = job.resident.as_ref().unwrap();
    let (source, stride, target, target_offset) = if job.index_plane {
        let stride = match job.indices {
            RenderMeshBufferInfo::Indexed {
                index_format: IndexFormat::Uint16,
                ..
            } => 2,
            _ => 4,
        };
        let (target, offset) = resident
            .index
            .as_ref()
            .ok_or("Missing batch index target")?;
        (
            allocator
                .mesh_index_slice(&prefix.id)
                .ok_or("Missing resident index prefix")?,
            stride,
            target,
            *offset,
        )
    } else {
        (
            allocator
                .mesh_vertex_slice(&prefix.id)
                .ok_or("Missing resident vertex prefix")?,
            job.stride as u64,
            &resident.vertex,
            resident.vertex_offset,
        )
    };
    // Small ordinary allocations can lack COPY_SRC on WebGL2. Their bytes
    // follow the same bounded CPU upload path as the appended geometry.
    if !source.buffer.usage().contains(BufferUsages::COPY_SRC) {
        return Ok(0);
    }
    let mut encoder =
        render
            .resource::<RenderDevice>()
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("Copy bounded settled batch prefix"),
            });
    encoder.copy_buffer_to_buffer(
        source.buffer,
        u64::from(source.range.start) * stride + job.offset as u64,
        target,
        target_offset + job.offset as u64,
        bytes as u64,
    );
    render.resource::<RenderQueue>().submit([encoder.finish()]);
    Ok(bytes)
}
fn vertex_chunk(mesh: &Mesh, offset: usize, budget: usize) -> Vec<u8> {
    let stride = mesh.get_vertex_size() as usize;
    let first = offset / stride;
    let count = (budget / stride).min(mesh.count_vertices() - first);
    let mut result = vec![0; count * stride];
    let mut attribute_offset = 0;
    for (_, values) in mesh.attributes() {
        let size = VertexFormat::from(values).size() as usize;
        let bytes = values.get_bytes();
        for vertex in 0..count {
            let dst = vertex * stride + attribute_offset;
            let src = (first + vertex) * size;
            result[dst..dst + size].copy_from_slice(&bytes[src..src + size]);
        }
        attribute_offset += size;
    }
    result
}
fn index_chunk(mesh: &Mesh, offset: usize, budget: usize) -> (Vec<u8>, usize) {
    let bytes = mesh.get_index_buffer_bytes().unwrap_or(&[]);
    let count = (bytes.len() - offset).min(budget / 4 * 4);
    let mut data = bytes[offset..offset + count].to_vec();
    data.resize(data.len().next_multiple_of(4), 0);
    (data, count)
}
fn cancel(render: &mut World, id: AssetId<Mesh>) {
    render.init_resource::<BufferPool>();
    render.resource_scope(|world, mut pool: Mut<BufferPool>| {
        world.resource_mut::<RenderAssets<RenderMesh>>().remove(id);
        let mut allocator = world.resource_mut::<MeshAllocator>();
        // Only caller-owned dedicated slabs enter the pool. Queued draws and
        // later writes share one ordered queue; reuse preserves zero base vertex.
        for class in [ElementClass::Vertex, ElementClass::Index] {
            let key = MeshAllocationKey::new(id, class);
            let Some(slab_id) = allocator.key_to_slab.get(&key).copied() else {
                continue;
            };
            if matches!(allocator.slabs.get(&slab_id), Some(Slab::LargeObject(_))) {
                allocator.key_to_slab.remove(&key);
                let slab = allocator.slabs.remove(&slab_id).unwrap();
                pool.put((slab_id, slab));
            } else {
                let mut stage = allocator.stage_deallocation();
                stage.free(&key);
                stage.commit();
            }
        }
    });
}
pub fn prepare(app: &mut App) -> Result<(), String> {
    let mut profile = crate::profiling::span(app.world(), "kit.mesh_upload");
    let Some(mut uploads) = app.world_mut().remove_resource::<Uploads>() else {
        return Ok(());
    };
    let result = (|| {
        let started = bevy::platform::time::Instant::now();
        let mut retired = 0;
        while retired < RETIRE_MESHES_PER_FRAME {
            let Some(mesh) = uploads.retired.pop_front() else {
                break;
            };
            if let Some(render) = app.get_sub_app_mut(RenderApp) {
                cancel(render.world_mut(), mesh.id());
            }
            app.world_mut()
                .resource_mut::<Assets<Mesh>>()
                .remove(mesh.id());
            retired += 1;
            if started.elapsed().as_secs_f64() >= RETIRE_SECONDS {
                break;
            }
        }
        profile.set_arg("retired", retired);
        profile.set_arg("retiring", uploads.retired.len());
        let mut budget = BYTES_PER_FRAME;
        let mut advanced = false;
        let mut allocated = false;
        while let Some(mut job) = uploads.jobs.pop_front() {
            if advanced && started.elapsed().as_secs_f64() >= UPLOAD_SECONDS {
                uploads.jobs.push_front(job);
                break;
            }
            advanced = true;
            if !uploads.owned.contains(&job.id) {
                // Its queued retirement owns any allocated buffers. Do not
                // continue uploading a cancelled replacement or free it twice.
                continue;
            }
            if !app.world().resource::<Assets<Mesh>>().contains(job.id) {
                uploads.owned.remove(&job.id);
                if job.resident.is_some() {
                    cancel(app.sub_app_mut(RenderApp).world_mut(), job.id);
                }
                continue;
            }
            if job.resident.is_none() {
                if allocated {
                    uploads.jobs.push_front(job);
                    break;
                }
                let resident = allocate(&mut job, app.sub_app_mut(RenderApp).world_mut())?;
                allocated |= resident.new_buffers;
                job.resident = Some(resident);
            }
            let source = app.world().resource::<Assets<Mesh>>().get(job.id).unwrap();
            let index_bytes = source.get_index_buffer_bytes().map_or(0, <[_]>::len);
            if job.index_plane && job.offset == index_bytes {
                let resident = job.resident.take().unwrap();
                app.sub_app_mut(RenderApp)
                    .world_mut()
                    .resource_mut::<RenderAssets<RenderMesh>>()
                    .insert(job.id, resident.mesh);
                continue;
            }
            let copied = copy_prefix(&job, app.sub_app(RenderApp).world(), budget)?;
            if copied > 0 {
                job.offset += copied;
                budget -= copied;
            } else {
                let chunk_budget = budget.min(CHUNK_BYTES);
                let (data, consumed) = if job.index_plane {
                    index_chunk(source, job.offset, chunk_budget)
                } else {
                    let data = vertex_chunk(source, job.offset, chunk_budget);
                    let count = data.len();
                    (data, count)
                };
                if data.is_empty() {
                    uploads.jobs.push_front(job);
                    break;
                }
                let resident = job.resident.as_ref().unwrap();
                let queue = app.sub_app(RenderApp).world().resource::<RenderQueue>();
                let (buffer, offset) = if job.index_plane {
                    let (buffer, offset) = resident.index.as_ref().unwrap();
                    (buffer, *offset)
                } else {
                    (&resident.vertex, resident.vertex_offset)
                };
                queue.write_buffer(buffer, offset + job.offset as u64, &data);
                job.offset += consumed;
                budget -= data.len();
            }
            if !job.index_plane && job.offset == job.vertex_bytes {
                job.index_plane = true;
                job.offset = 0;
            }
            let index_bytes = app
                .world()
                .resource::<Assets<Mesh>>()
                .get(job.id)
                .unwrap()
                .get_index_buffer_bytes()
                .map_or(0, <[_]>::len);
            if job.index_plane && job.offset == index_bytes {
                let resident = job.resident.take().unwrap();
                app.sub_app_mut(RenderApp)
                    .world_mut()
                    .resource_mut::<RenderAssets<RenderMesh>>()
                    .insert(job.id, resident.mesh);
            } else {
                uploads.jobs.push_front(job);
            }
            if budget < 256 {
                break;
            }
        }
        Ok(())
    })();
    app.world_mut().insert_resource(uploads);
    profile.set_arg("budget", BYTES_PER_FRAME);
    profile.set_arg("copy_chunk", COPY_CHUNK_BYTES);
    profile.set_arg("chunk", CHUNK_BYTES);
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_vertex_chunks_match_bevy_packing_exactly_and_preserve_the_layout() {
        let mut mesh = Mesh::from(Cuboid::new(2., 3., 4.));
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_COLOR,
            vec![[0.2, 0.5, 0.8, 1.]; mesh.count_vertices()],
        );
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_TANGENT,
            vec![[1., 0., 0., -1.]; mesh.count_vertices()],
        );
        let expected = mesh.create_packed_vertex_buffer_data();
        let stride = mesh.get_vertex_size() as usize;
        for budget in [stride, stride * 3, stride * 5, 256 * 1024] {
            let mut actual = vec![];
            while actual.len() < expected.len() {
                actual.extend(vertex_chunk(&mesh, actual.len(), budget));
            }
            assert_eq!(actual, expected);
        }
        let head = header(&mesh).unwrap();
        let mut layouts = bevy::mesh::MeshVertexBufferLayouts::default();
        assert_eq!(
            mesh.get_mesh_vertex_buffer_layout(&mut layouts),
            head.get_mesh_vertex_buffer_layout(&mut layouts)
        );
    }

    #[test]
    fn index_chunks_preserve_both_formats_and_pad_only_the_final_write() {
        for indices in [Indices::U16(vec![0, 1, 2]), Indices::U32(vec![0, 1, 2])] {
            let mut mesh = Mesh::from(Cuboid::default());
            mesh.insert_indices(indices);
            let expected = mesh.get_index_buffer_bytes().unwrap();
            for budget in [4, 8, BYTES_PER_FRAME] {
                let mut data = vec![];
                let mut offset = 0;
                while offset < expected.len() {
                    let (chunk, consumed) = index_chunk(&mesh, offset, budget);
                    assert!(consumed > 0);
                    assert!(chunk.len() <= budget && chunk.len().is_multiple_of(4));
                    assert!(chunk[consumed..].iter().all(|b| *b == 0));
                    data.extend_from_slice(&chunk[..consumed]);
                    offset += consumed;
                }
                assert_eq!(data, expected);
            }
        }
    }

    #[test]
    fn cancelling_an_unallocated_upload_needs_no_render_world_and_drops_the_job() {
        let mut app = App::new();
        app.world_mut().init_resource::<Assets<Mesh>>();
        let mut mesh = Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            RenderAssetUsages::all(),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0., 0., 0.]; 100000]);
        let handle = add_with_prefix(app.world_mut(), mesh, None, None).unwrap();
        assert_eq!(app.world().resource::<Uploads>().jobs.len(), 1);
        assert_eq!(
            app.world()
                .resource::<Assets<Mesh>>()
                .get(&handle)
                .unwrap()
                .asset_usage,
            RenderAssetUsages::MAIN_WORLD
        );
        retire(app.world_mut(), handle);
        prepare(&mut app).unwrap();
        assert!(app.world().resource::<Uploads>().jobs.is_empty());
        assert!(app.world().resource::<Uploads>().owned.is_empty());
        assert!(app.world().resource::<Uploads>().retired.is_empty());
    }

    #[test]
    fn retiring_a_large_cohort_keeps_sources_alive_and_reclaims_them_in_bounded_steps() {
        let mut app = App::new();
        app.world_mut().init_resource::<Assets<Mesh>>();
        let count = RETIRE_MESHES_PER_FRAME * 3;
        let mut ids = Vec::new();
        for _ in 0..count {
            let mesh = Mesh::new(
                bevy::mesh::PrimitiveTopology::TriangleList,
                RenderAssetUsages::all(),
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0., 0., 0.]; 10000]);
            let handle = add_with_prefix(app.world_mut(), mesh, None, None).unwrap();
            ids.push(handle.id());
            retire(app.world_mut(), handle);
        }
        assert!(
            ids.iter()
                .all(|id| app.world().resource::<Assets<Mesh>>().contains(*id))
        );
        prepare(&mut app).unwrap();
        let pending = app.world().resource::<Uploads>().retired.len();
        assert!(pending >= count - RETIRE_MESHES_PER_FRAME && pending < count);
        assert!(app.world().resource::<Uploads>().jobs.is_empty());
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), pending);
        for _ in 0..count {
            prepare(&mut app).unwrap();
        }
        assert!(app.world().resource::<Uploads>().retired.is_empty());
        assert!(app.world().resource::<Assets<Mesh>>().is_empty());
    }

    #[test]
    fn prefix_copy_preserves_index_alignment_and_reuploads_promoted_indices() {
        for vertices in [10000, 70000] {
            let mut world = World::new();
            world.init_resource::<Assets<Mesh>>();
            let mut source = Mesh::new(
                bevy::mesh::PrimitiveTopology::TriangleList,
                RenderAssetUsages::MAIN_WORLD,
            );
            source.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0., 0., 0.]; vertices]);
            source.insert_indices(Indices::U16(vec![0, 1, 2]));
            let handle = world.resource_mut::<Assets<Mesh>>().add(source.clone());
            let mut merged = source.clone();
            merged.merge(&source).unwrap();
            let promoted = index_format(&merged) == Some(IndexFormat::Uint32);
            let expected = merged.create_packed_vertex_buffer_data();
            add_with_prefix(&mut world, merged, Some(&handle), None).unwrap();
            let prefix = world.resource::<Uploads>().jobs[0].prefix.as_ref().unwrap();
            assert_eq!(prefix.vertex_bytes, vertices * 12);
            assert_eq!(prefix.index_bytes, if promoted { 0 } else { 4 });
            assert_eq!(
                source.create_packed_vertex_buffer_data(),
                expected[..prefix.vertex_bytes]
            );
        }
    }
}
#[test]
fn reusable_buffer_capacity_is_aligned_bounded_and_covers_the_upload() {
    for bytes in [4, 12, 65540, 1000000, 60000000, 128 * 1024 * 1024] {
        let capacity = buffer_capacity(bytes, 256 * 1024 * 1024).unwrap();
        assert!(capacity >= bytes && capacity <= bytes * 2);
        assert!(capacity.is_multiple_of(4));
    }
    assert_eq!(buffer_capacity(1000000, 1000000).unwrap(), 1000000);
    assert!(buffer_capacity(1000004, 1000000).is_err());
    assert!(buffer_capacity(0, 1000000).is_err());
    assert!(buffer_capacity(u64::MAX, u64::MAX).is_err());
}

#[test]
fn prefix_copies_share_the_frame_byte_budget_and_preserve_alignment() {
    let prefix = COPY_CHUNK_BYTES * 5 + 4;
    let mut offset = 0;
    while offset < prefix {
        let mut budget = BYTES_PER_FRAME;
        while budget > 0 && offset < prefix {
            let count = prefix_chunk(prefix, offset, budget);
            assert!(count > 0 && count <= COPY_CHUNK_BYTES && count <= budget);
            assert!(count.is_multiple_of(4));
            offset += count;
            budget -= count;
        }
        assert!(BYTES_PER_FRAME - budget <= BYTES_PER_FRAME);
    }
    assert_eq!(offset, prefix);
    assert_eq!(prefix_chunk(4, 0, 3), 0);
    assert_eq!(prefix_chunk(4, 4, 4096), 0);
}
