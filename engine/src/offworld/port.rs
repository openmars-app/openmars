//! Place each rigid module in its own local tangent frame on the rendered surface.
use super::flight::Pose;
use crate::space::config;
use bevy::math::{DMat3, DQuat, DVec2, DVec3};
use openmars_scene::{
    SceneSnapshot,
    geometry::{
        AxialPoint, BOARD_SCALE, BoardPoint, BodyProjection, HEX_SIZE, MARS_RADIUS,
        terrain::ReliefMap,
    },
    view::BodyId,
};
pub struct Surface<'a> {
    radius: f64,
    normal: DVec3,
    axes: DQuat,
    relief: Option<&'a ReliefMap>,
}
impl<'a> Surface<'a> {
    pub fn mars(
        scene: &SceneSnapshot,
        relief: &'a ReliefMap,
        inward_extent: f64,
    ) -> Result<Self, String> {
        let outward = DVec2::new(0.75f64.sqrt(), -0.5);
        let tangent = DVec2::new(-outward.y, outward.x);
        let projection = BodyProjection::MARS;
        let points = scene
            .tiles
            .iter()
            .filter(|t| t.location == "mars" && t.terrain != "empty")
            .map(|t| {
                let p = projection.hex_center(AxialPoint { q: t.q, r: t.r });
                DVec2::new(p.x, p.y)
            })
            .collect::<Vec<_>>();
        let extent = points.iter().map(|p| p.dot(outward)).fold(0., f64::max);
        // Keep the entire pad beyond the hex corners and reserve an approach lane.
        let edge = extent + HEX_SIZE * BOARD_SCALE + inward_extent + 0.04;
        let along = points
            .iter()
            .filter(|p| p.dot(outward) > extent - HEX_SIZE * BOARD_SCALE)
            .map(|p| p.dot(tangent))
            .min_by(|a, b| a.abs().total_cmp(&b.abs()))
            .unwrap_or(0.);
        let start = outward * edge + tangent * along;
        let project = |p: DVec2| {
            projection
                .normal(BoardPoint { x: p.x, y: p.y })
                .map(DVec3::from_array)
                .map_err(|e| e.to_string())
        };
        let n = project(start)?;
        Ok(Self::new(
            MARS_RADIUS,
            n,
            project(start + tangent * 0.001)? - n,
            Some(relief),
        ))
    }
    pub fn colony(body: BodyId) -> Self {
        // The southern, near-side site is in Voyager's mapped region on Miranda.
        let normal = DVec3::new(0.2, -0.62, 0.76).normalize();
        Self::new(config::config(body).radius, normal, DVec3::X, None)
    }
    fn new(radius: f64, normal: DVec3, east: DVec3, relief: Option<&'a ReliefMap>) -> Self {
        let x = (east - normal * east.dot(normal)).normalize();
        let axes = DQuat::from_mat3(&DMat3::from_cols(x, normal, x.cross(normal))).normalize();
        Self {
            radius,
            normal,
            axes,
            relief,
        }
    }
    fn point(&self, x: f64, z: f64) -> DVec3 {
        let n = (self.normal * self.radius + self.axes * DVec3::new(x, 0., z)).normalize();
        // Intersect the actual UV mesh facet. A smooth mathematical sphere can
        // float a small landing pad visibly above the polygonal limb.
        let (width, height) = if self.relief.is_some() {
            (512., 256.)
        } else {
            (96., 64.)
        };
        let u = n.z.atan2(-n.x).rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU * width;
        let v = n.y.clamp(-1., 1.).acos() / std::f64::consts::PI * height;
        let vertex = |dx: f64, dy: f64| {
            let phi = (u.floor() + dx) / width * std::f64::consts::TAU;
            let theta = (v.floor() + dy) / height * std::f64::consts::PI;
            let dir = DVec3::new(
                -phi.cos() * theta.sin(),
                theta.cos(),
                phi.sin() * theta.sin(),
            );
            dir * (self.radius
                + self
                    .relief
                    .and_then(|m| m.sample_direction(dir.to_array()).ok())
                    .unwrap_or(0.))
        };
        let (a, b, c) = if self.relief.is_some() {
            if v.fract() < u.fract() {
                (vertex(0., 0.), vertex(1., 0.), vertex(1., 1.))
            } else {
                (vertex(0., 0.), vertex(1., 1.), vertex(0., 1.))
            }
        } else if v.fract() + u.fract() < 1. {
            (vertex(0., 0.), vertex(1., 0.), vertex(0., 1.))
        } else {
            (vertex(1., 0.), vertex(0., 1.), vertex(1., 1.))
        };
        let face = (b - a).cross(c - a);
        let denom = face.dot(n);
        if denom.abs() < 1e-16 {
            return n * self.radius;
        }
        n * (face.dot(a) / denom)
    }
    pub fn module(&self, offset: [f64; 3], yaw: f64) -> Pose {
        let [x, y, z] = offset;
        let p = self.point(x, z);
        let dx = (self.point(x + 0.0002, z) - self.point(x - 0.0002, z)).normalize();
        let dz = self.point(x, z + 0.0002) - self.point(x, z - 0.0002);
        let up = dz.cross(dx).normalize();
        Pose {
            position: p + up * y,
            rotation: (DQuat::from_mat3(&DMat3::from_cols(dx, up, dx.cross(up)))
                * DQuat::from_rotation_y(yaw))
            .normalize(),
        }
    }
}
