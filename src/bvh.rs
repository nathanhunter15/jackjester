use crate::math::{Aabb, Ray, Vec3};
use crate::scene::Scene;

#[derive(Debug, Clone, Copy)]
pub struct Tri {
    pub v0: Vec3,
    pub e1: Vec3,
    pub e2: Vec3,
    pub n0: Vec3,
    pub n1: Vec3,
    pub n2: Vec3,
    pub ng: Vec3,
    pub centroid: Vec3,
    pub aabb: Aabb,
    pub part_idx: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct Hit {
    pub t: f64,
    pub pos: Vec3,
    pub normal: Vec3,     // interpolated smooth shading normal (facing ray)
    pub geo_normal: Vec3, // geometric normal (facing ray)
    pub front_face: bool,
    pub part_idx: u32,
    pub tri_idx: u32,
    pub bary: (f64, f64), // (u, v); w = 1 - u - v
}

#[derive(Debug, Clone, Copy)]
struct BvhNode {
    aabb: Aabb,
    left_or_first: u32,
    count: u32, // > 0 => leaf, 0 => interior (left = left_or_first, right = left_or_first + 1)
}

pub struct Bvh {
    nodes: Vec<BvhNode>,
    tris: Vec<Tri>,
    indices: Vec<u32>,
}

impl Bvh {
    pub fn build(scene: &Scene) -> Self {
        let mut tris = Vec::new();
        for (pi, part) in scene.parts.iter().enumerate() {
            let smooth_normals = part.mesh.compute_smooth_normals(part.smooth_angle);
            for (ti, &[ia, ib, ic]) in part.mesh.tris.iter().enumerate() {
                let v0 = part.mesh.verts[ia as usize];
                let v1 = part.mesh.verts[ib as usize];
                let v2 = part.mesh.verts[ic as usize];
                let e1 = v1 - v0;
                let e2 = v2 - v0;
                let cr = e1.cross(e2);
                if cr.len_sq() < 1e-22 {
                    continue;
                }
                let ng = cr.normalize();
                let sn = smooth_normals[ti];
                let mut aabb = Aabb::EMPTY;
                aabb.expand_point(v0);
                aabb.expand_point(v1);
                aabb.expand_point(v2);
                tris.push(Tri {
                    v0,
                    e1,
                    e2,
                    n0: sn[0],
                    n1: sn[1],
                    n2: sn[2],
                    ng,
                    centroid: (v0 + v1 + v2) * (1.0 / 3.0),
                    aabb,
                    part_idx: pi as u32,
                });
            }
        }

        let n = tris.len();
        let indices: Vec<u32> = (0..n as u32).collect();
        let mut nodes = Vec::with_capacity(n.max(1) * 2);
        if n > 0 {
            nodes.push(BvhNode {
                aabb: Aabb::EMPTY,
                left_or_first: 0,
                count: n as u32,
            });
            let mut bvh = Self { nodes, tris, indices };
            bvh.update_bounds(0);
            bvh.subdivide(0, 0);
            return bvh;
        }
        Self { nodes, tris, indices }
    }

    fn update_bounds(&mut self, node_idx: usize) {
        let first = self.nodes[node_idx].left_or_first as usize;
        let count = self.nodes[node_idx].count as usize;
        let mut aabb = Aabb::EMPTY;
        for i in first..first + count {
            aabb.expand_aabb(&self.tris[self.indices[i] as usize].aabb);
        }
        self.nodes[node_idx].aabb = aabb;
    }

    fn subdivide(&mut self, node_idx: usize, depth: usize) {
        let count = self.nodes[node_idx].count as usize;
        if count <= 4 || depth >= 48 {
            return;
        }
        let first = self.nodes[node_idx].left_or_first as usize;
        let parent_area = self.nodes[node_idx].aabb.surface_area();

        // Compute centroid bounds
        let mut cb = Aabb::EMPTY;
        for i in first..first + count {
            cb.expand_point(self.tris[self.indices[i] as usize].centroid);
        }

        // Binned SAH across 3 axes (12 bins)
        const BINS: usize = 12;
        let mut best_axis = 0usize;
        let mut best_split = 0.0f64;
        let mut best_cost = f64::INFINITY;

        for axis in 0..3 {
            let lo = cb.min.axis(axis);
            let hi = cb.max.axis(axis);
            let extent = hi - lo;
            if extent < 1e-9 {
                continue;
            }
            let scale = BINS as f64 / extent;
            let mut bin_bounds = [Aabb::EMPTY; BINS];
            let mut bin_counts = [0usize; BINS];

            for i in first..first + count {
                let t = &self.tris[self.indices[i] as usize];
                let b = (((t.centroid.axis(axis) - lo) * scale) as usize).min(BINS - 1);
                bin_counts[b] += 1;
                bin_bounds[b].expand_aabb(&t.aabb);
            }

            let mut left_area = [0.0f64; BINS - 1];
            let mut left_count = [0usize; BINS - 1];
            let mut la = Aabb::EMPTY;
            let mut lc = 0usize;
            for i in 0..BINS - 1 {
                lc += bin_counts[i];
                la.expand_aabb(&bin_bounds[i]);
                left_count[i] = lc;
                left_area[i] = if lc > 0 { la.surface_area() } else { 0.0 };
            }

            let mut ra = Aabb::EMPTY;
            let mut rc = 0usize;
            for i in (0..BINS - 1).rev() {
                rc += bin_counts[i + 1];
                ra.expand_aabb(&bin_bounds[i + 1]);
                let right_area = if rc > 0 { ra.surface_area() } else { 0.0 };
                let cost = left_count[i] as f64 * left_area[i] + rc as f64 * right_area;
                if cost > 0.0 && cost < best_cost {
                    best_cost = cost;
                    best_axis = axis;
                    best_split = lo + extent * ((i + 1) as f64 / BINS as f64);
                }
            }
        }

        let leaf_cost = count as f64 * parent_area;
        if best_cost >= leaf_cost && count <= 8 {
            return;
        }

        // Partition in-place
        let mut i = first;
        let mut j = first + count - 1;
        while i <= j {
            let c = self.tris[self.indices[i] as usize].centroid.axis(best_axis);
            if c < best_split {
                i += 1;
            } else {
                self.indices.swap(i, j);
                if j == 0 {
                    break;
                }
                j -= 1;
            }
        }
        let left_count = i - first;
        if left_count == 0 || left_count == count {
            // Fallback midpoint split
            let mid = count / 2;
            let left_idx = self.nodes.len() as u32;
            self.nodes.push(BvhNode {
                aabb: Aabb::EMPTY,
                left_or_first: first as u32,
                count: mid as u32,
            });
            self.nodes.push(BvhNode {
                aabb: Aabb::EMPTY,
                left_or_first: (first + mid) as u32,
                count: (count - mid) as u32,
            });
            self.nodes[node_idx].left_or_first = left_idx;
            self.nodes[node_idx].count = 0;
            self.update_bounds(left_idx as usize);
            self.update_bounds(left_idx as usize + 1);
            self.subdivide(left_idx as usize, depth + 1);
            self.subdivide(left_idx as usize + 1, depth + 1);
            return;
        }

        let left_idx = self.nodes.len() as u32;
        self.nodes.push(BvhNode {
            aabb: Aabb::EMPTY,
            left_or_first: first as u32,
            count: left_count as u32,
        });
        self.nodes.push(BvhNode {
            aabb: Aabb::EMPTY,
            left_or_first: i as u32,
            count: (count - left_count) as u32,
        });
        self.nodes[node_idx].left_or_first = left_idx;
        self.nodes[node_idx].count = 0;
        self.update_bounds(left_idx as usize);
        self.update_bounds(left_idx as usize + 1);
        self.subdivide(left_idx as usize, depth + 1);
        self.subdivide(left_idx as usize + 1, depth + 1);
    }

    pub fn intersect(&self, ray: &Ray, t_min: f64, mut t_max: f64) -> Option<Hit> {
        if self.nodes.is_empty() {
            return None;
        }
        if self.nodes[0].aabb.intersect_ray(ray.orig, ray.inv_dir, t_min, t_max).is_none() {
            return None;
        }

        let mut stack = [0u32; 64];
        let mut sp = 0usize;
        let mut cur = 0u32;
        let mut best: Option<(f64, f64, f64, usize)> = None;

        loop {
            let node = &self.nodes[cur as usize];
            if node.count > 0 {
                let first = node.left_or_first as usize;
                let end = first + node.count as usize;
                for i in first..end {
                    let ti = self.indices[i] as usize;
                    let tri = &self.tris[ti];
                    if let Some((t, u, v)) = intersect_tri(ray, tri, t_min, t_max) {
                        t_max = t;
                        best = Some((t, u, v, ti));
                    }
                }
                if sp == 0 {
                    break;
                }
                sp -= 1;
                cur = stack[sp];
            } else {
                let left = node.left_or_first;
                let right = left + 1;
                let dl = self.nodes[left as usize]
                    .aabb
                    .intersect_ray(ray.orig, ray.inv_dir, t_min, t_max);
                let dr = self.nodes[right as usize]
                    .aabb
                    .intersect_ray(ray.orig, ray.inv_dir, t_min, t_max);
                match (dl, dr) {
                    (Some(tl), Some(tr)) => {
                        if tl < tr {
                            stack[sp] = right;
                            sp += 1;
                            cur = left;
                        } else {
                            stack[sp] = left;
                            sp += 1;
                            cur = right;
                        }
                    }
                    (Some(_), None) => cur = left,
                    (None, Some(_)) => cur = right,
                    (None, None) => {
                        if sp == 0 {
                            break;
                        }
                        sp -= 1;
                        cur = stack[sp];
                    }
                }
            }
        }

        let (t, u, v, ti) = best?;
        let tri = &self.tris[ti];
        let w = 1.0 - u - v;
        let interp_n = (tri.n0 * w + tri.n1 * u + tri.n2 * v).normalize();
        let front_face = ray.dir.dot(tri.ng) < 0.0;
        let geo_normal = if front_face { tri.ng } else { -tri.ng };
        let mut normal = if front_face { interp_n } else { -interp_n };
        // Guard against grazing smooth normal flipping behind geometric hemisphere
        if normal.dot(geo_normal) < 0.0 {
            normal = geo_normal;
        }
        Some(Hit {
            t,
            pos: ray.at(t),
            normal,
            geo_normal,
            front_face,
            part_idx: tri.part_idx,
            tri_idx: ti as u32,
            bary: (u, v),
        })
    }

    /// Collect multiple depth-sorted hits along a ray (used for multi-layer X-Ray & internal contour rendering).
    pub fn intersect_all(&self, ray: &Ray, t_min: f64, t_max: f64, max_hits: usize) -> Vec<Hit> {
        let mut hits = Vec::new();
        if self.nodes.is_empty() {
            return hits;
        }
        if self.nodes[0].aabb.intersect_ray(ray.orig, ray.inv_dir, t_min, t_max).is_none() {
            return hits;
        }
        let mut stack = [0u32; 64];
        let mut sp = 0usize;
        let mut cur = 0u32;

        loop {
            let node = &self.nodes[cur as usize];
            if node.count > 0 {
                let first = node.left_or_first as usize;
                let end = first + node.count as usize;
                for i in first..end {
                    let ti = self.indices[i] as usize;
                    let tri = &self.tris[ti];
                    if let Some((t, u, v)) = intersect_tri(ray, tri, t_min, t_max) {
                        let w = 1.0 - u - v;
                        let interp_n = (tri.n0 * w + tri.n1 * u + tri.n2 * v).normalize();
                        let front_face = ray.dir.dot(tri.ng) < 0.0;
                        let geo_normal = if front_face { tri.ng } else { -tri.ng };
                        let mut normal = if front_face { interp_n } else { -interp_n };
                        if normal.dot(geo_normal) < 0.0 {
                            normal = geo_normal;
                        }
                        hits.push(Hit {
                            t,
                            pos: ray.at(t),
                            normal,
                            geo_normal,
                            front_face,
                            part_idx: tri.part_idx,
                            tri_idx: ti as u32,
                            bary: (u, v),
                        });
                    }
                }
                if sp == 0 {
                    break;
                }
                sp -= 1;
                cur = stack[sp];
            } else {
                let left = node.left_or_first;
                let right = left + 1;
                let dl = self.nodes[left as usize]
                    .aabb
                    .intersect_ray(ray.orig, ray.inv_dir, t_min, t_max);
                let dr = self.nodes[right as usize]
                    .aabb
                    .intersect_ray(ray.orig, ray.inv_dir, t_min, t_max);
                match (dl, dr) {
                    (Some(_), Some(_)) => {
                        stack[sp] = right;
                        sp += 1;
                        cur = left;
                    }
                    (Some(_), None) => cur = left,
                    (None, Some(_)) => cur = right,
                    (None, None) => {
                        if sp == 0 {
                            break;
                        }
                        sp -= 1;
                        cur = stack[sp];
                    }
                }
            }
        }
        hits.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
        if hits.len() > max_hits {
            hits.truncate(max_hits);
        }
        hits
    }

    /// Compute shadow visibility transmittance between `ray.orig` and `t_max`.
    /// Opaque geometry blocks light completely (returns Vec3::ZERO).
    /// Glass/transmissive geometry passes tinted transparent shadows!
    pub fn shadow_transmittance(&self, ray: &Ray, t_min: f64, t_max: f64, scene: &Scene) -> Vec3 {
        if self.nodes.is_empty() {
            return Vec3::ONE;
        }
        if self.nodes[0].aabb.intersect_ray(ray.orig, ray.inv_dir, t_min, t_max).is_none() {
            return Vec3::ONE;
        }

        let mut stack = [0u32; 64];
        let mut sp = 0usize;
        let mut cur = 0u32;
        let mut trans = Vec3::ONE;

        loop {
            let node = &self.nodes[cur as usize];
            if node.count > 0 {
                let first = node.left_or_first as usize;
                let end = first + node.count as usize;
                for i in first..end {
                    let ti = self.indices[i] as usize;
                    let tri = &self.tris[ti];
                    if intersect_tri(ray, tri, t_min, t_max).is_some() {
                        let mat = &scene.parts[tri.part_idx as usize].material;
                        if mat.transmission <= 0.02 {
                            return Vec3::ZERO;
                        }
                        // Approximate caustic / glass shadow transmittance
                        let cos_i = ray.dir.dot(tri.ng).abs();
                        let fresnel = schlick(cos_i, ((mat.ior - 1.0) / (mat.ior + 1.0)).powi(2));
                        let pass = mat.transmission * (1.0 - fresnel * 0.5);
                        let tint = Vec3::new(
                            (-mat.absorption.x * 0.04).exp(),
                            (-mat.absorption.y * 0.04).exp(),
                            (-mat.absorption.z * 0.04).exp(),
                        );
                        trans = trans.mul_elem(mat.albedo.mul_elem(tint) * pass.sqrt());
                        if trans.max_component() < 0.01 {
                            return Vec3::ZERO;
                        }
                    }
                }
                if sp == 0 {
                    break;
                }
                sp -= 1;
                cur = stack[sp];
            } else {
                let left = node.left_or_first;
                let right = left + 1;
                let dl = self.nodes[left as usize]
                    .aabb
                    .intersect_ray(ray.orig, ray.inv_dir, t_min, t_max);
                let dr = self.nodes[right as usize]
                    .aabb
                    .intersect_ray(ray.orig, ray.inv_dir, t_min, t_max);
                match (dl, dr) {
                    (Some(_), Some(_)) => {
                        stack[sp] = right;
                        sp += 1;
                        cur = left;
                    }
                    (Some(_), None) => cur = left,
                    (None, Some(_)) => cur = right,
                    (None, None) => {
                        if sp == 0 {
                            break;
                        }
                        sp -= 1;
                        cur = stack[sp];
                    }
                }
            }
        }
        trans
    }
}

#[inline]
fn intersect_tri(ray: &Ray, tri: &Tri, t_min: f64, t_max: f64) -> Option<(f64, f64, f64)> {
    let h = ray.dir.cross(tri.e2);
    let det = tri.e1.dot(h);
    if det.abs() < 1e-13 {
        return None;
    }
    let inv = 1.0 / det;
    let s = ray.orig - tri.v0;
    let u = inv * s.dot(h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(tri.e1);
    let v = inv * ray.dir.dot(q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = inv * tri.e2.dot(q);
    if t > t_min && t < t_max {
        Some((t, u, v))
    } else {
        None
    }
}

#[inline]
fn schlick(cos_theta: f64, f0: f64) -> f64 {
    f0 + (1.0 - f0) * (1.0 - cos_theta.clamp(0.0, 1.0)).powi(5)
}
