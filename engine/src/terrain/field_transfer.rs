//! Bounded transfer into unpublished terrain textures. The visible terrain
//! keeps its previous complete images until every row has reached the GPU.
use bevy::{
    prelude::Image,
    render::{
        render_resource::{
            Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect,
            TextureFormat,
        },
        renderer::{RenderDevice, RenderQueue},
        texture::GpuImage,
    },
};

// Only new or changed layers cross the CPU/GPU boundary during play.
const BYTES_PER_FRAME: usize = 1024 * 1024;
struct Plane {
    bytes: Vec<u8>,
    width: u32,
    height: u32,
    layers: u32,
    row_bytes: usize,
}
struct Chunk {
    plane: usize,
    layer: u32,
    row: u32,
    rows: u32,
    offset: usize,
    bytes: usize,
}
pub(super) struct FieldTransfer {
    planes: [Plane; 2],
    copied: Vec<bool>,
    plane: usize,
    layer: u32,
    row: u32,
}
impl FieldTransfer {
    pub(super) fn take(images: &mut [Image; 2]) -> Result<Self, String> {
        for image in images.iter() {
            let pixel_bytes = match image.texture_descriptor.format {
                TextureFormat::Rgba16Float => 8,
                TextureFormat::Rgba8Unorm => 4,
                _ => return Err("Invalid terrain transfer format".into()),
            };
            let size = image.texture_descriptor.size;
            let bytes = (size.width as usize)
                .checked_mul(size.height as usize)
                .and_then(|v| v.checked_mul(size.depth_or_array_layers as usize))
                .and_then(|v| v.checked_mul(pixel_bytes));
            if size.width == 0
                || size.height == 0
                || size.depth_or_array_layers == 0
                || bytes.is_none()
                || image.data.as_ref().map(Vec::len) != bytes
            {
                return Err("Invalid terrain transfer pixels".into());
            }
        }
        let planes = images.each_mut().map(|image| {
            let size = image.texture_descriptor.size;
            Plane {
                bytes: image.data.take().unwrap(),
                width: size.width,
                height: size.height,
                layers: size.depth_or_array_layers,
                row_bytes: size.width as usize
                    * if image.texture_descriptor.format == TextureFormat::Rgba16Float {
                        8
                    } else {
                        4
                    },
            }
        });
        Ok(Self {
            copied: Vec::new(),
            planes,
            plane: 0,
            layer: 0,
            row: 0,
        })
    }
    pub(super) fn reuse(
        &mut self,
        sources: &[Option<u32>],
        old: [&GpuImage; 2],
        new: [&GpuImage; 2],
        device: &RenderDevice,
        queue: &RenderQueue,
    ) {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Reuse published terrain layers"),
        });
        let mut dst = 0;
        while dst < sources.len() {
            let Some(src) = sources[dst] else {
                dst += 1;
                continue;
            };
            let mut count = 1;
            while sources.get(dst + count) == Some(&Some(src + count as u32)) {
                count += 1;
            }
            for ((before, after), plane) in old.iter().zip(new).zip(&self.planes) {
                let mut from = before.texture.as_image_copy();
                from.origin.z = src;
                let mut to = after.texture.as_image_copy();
                to.origin.z = dst as u32;
                encoder.copy_texture_to_texture(
                    from,
                    to,
                    Extent3d {
                        width: plane.width,
                        height: plane.height,
                        depth_or_array_layers: count as u32,
                    },
                );
            }
            dst += count;
        }
        queue.submit([encoder.finish()]);
        self.copied = sources.iter().map(Option::is_some).collect();
    }
    fn finish_layer(&mut self) {
        self.row = 0;
        self.layer += 1;
        if self.layer == self.planes[self.plane].layers {
            self.plane += 1;
            self.layer = 0;
        }
    }
    fn next(&mut self, budget: usize) -> Option<Chunk> {
        while self.plane < self.planes.len() && self.copied.get(self.layer as usize) == Some(&true)
        {
            self.finish_layer();
        }
        let plane = self.planes.get(self.plane)?;
        let rows = (budget / plane.row_bytes).min((plane.height - self.row) as usize) as u32;
        if rows == 0 {
            return None;
        }
        let chunk = Chunk {
            plane: self.plane,
            layer: self.layer,
            row: self.row,
            rows,
            offset: (self.layer as usize * plane.height as usize + self.row as usize)
                * plane.row_bytes,
            bytes: rows as usize * plane.row_bytes,
        };
        self.row += rows;
        if self.row == plane.height {
            self.finish_layer();
        }
        Some(chunk)
    }
    pub(super) fn advance(&mut self, images: [&GpuImage; 2], queue: &RenderQueue) -> bool {
        let mut budget = BYTES_PER_FRAME;
        while let Some(chunk) = self.next(budget) {
            let plane = &self.planes[chunk.plane];
            queue.write_texture(
                TexelCopyTextureInfo {
                    texture: &images[chunk.plane].texture,
                    mip_level: 0,
                    origin: Origin3d {
                        x: 0,
                        y: chunk.row,
                        z: chunk.layer,
                    },
                    aspect: TextureAspect::All,
                },
                &plane.bytes[chunk.offset..chunk.offset + chunk.bytes],
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(plane.row_bytes as u32),
                    rows_per_image: None,
                },
                Extent3d {
                    width: plane.width,
                    height: chunk.rows,
                    depth_or_array_layers: 1,
                },
            );
            budget -= chunk.bytes;
        }
        self.plane == self.planes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{asset::RenderAssetUsages, render::render_resource::TextureDimension};
    fn images() -> [Image; 2] {
        [
            (7, TextureFormat::Rgba16Float, 8),
            (14, TextureFormat::Rgba8Unorm, 4),
        ]
        .map(|(width, format, pixel_bytes)| {
            Image::new(
                Extent3d {
                    width,
                    height: 5,
                    depth_or_array_layers: 3,
                },
                TextureDimension::D2,
                (0..width as usize * 5 * 3 * pixel_bytes)
                    .map(|i| (i % 251) as u8)
                    .collect(),
                format,
                RenderAssetUsages::RENDER_WORLD,
            )
        })
    }
    #[test]
    fn bounded_chunks_preserve_every_pixel_row_and_array_layer() {
        for budget in [56, 113, 256, BYTES_PER_FRAME] {
            let mut images = images();
            let expected = images.each_ref().map(|image| image.data.clone().unwrap());
            let mut transfer = FieldTransfer::take(&mut images).unwrap();
            assert!(images.iter().all(|image| image.data.is_none()));
            let mut actual = expected.each_ref().map(|bytes| vec![0; bytes.len()]);
            while transfer.plane < 2 {
                let mut remaining = budget;
                let mut copied = 0;
                while let Some(chunk) = transfer.next(remaining) {
                    assert!(chunk.bytes <= remaining);
                    assert_eq!(
                        chunk.offset,
                        (chunk.layer as usize * 5 + chunk.row as usize) * 56
                    );
                    assert!(chunk.rows > 0 && chunk.row + chunk.rows <= 5);
                    actual[chunk.plane][chunk.offset..chunk.offset + chunk.bytes].copy_from_slice(
                        &transfer.planes[chunk.plane].bytes
                            [chunk.offset..chunk.offset + chunk.bytes],
                    );
                    remaining -= chunk.bytes;
                    copied += chunk.bytes;
                }
                assert!(copied > 0 && copied <= budget);
            }
            assert_eq!(actual, expected);
            assert!(transfer.next(budget).is_none());
        }
    }
    #[test]
    fn copied_layers_skip_cpu_upload_in_both_planes() {
        for copied in [vec![true, false, true], vec![true; 3], vec![false; 3]] {
            let mut transfer = FieldTransfer::take(&mut images()).unwrap();
            transfer.copied = copied.clone();
            let mut rows = [[0; 3]; 2];
            while let Some(chunk) = transfer.next(113) {
                rows[chunk.plane][chunk.layer as usize] += chunk.rows;
            }
            for plane in rows {
                for (layer, count) in plane.iter().enumerate() {
                    assert_eq!(*count, if copied[layer] { 0 } else { 5 });
                }
            }
        }
    }
    #[test]
    fn invalid_pixels_are_rejected_before_ownership_moves() {
        let mut images = images();
        images[1].data.as_mut().unwrap().pop();
        assert!(FieldTransfer::take(&mut images).is_err());
        assert!(images[0].data.is_some());
    }
}
