//! Whether a model can be drawn, and what it comes to. Without a GPU.

use crate::RenderError;
use crate::formula;
use crate::model::{RenderModel, RgbaTexture, limits};

/// What a model expands to, from [`validate_model`] (no GPU needed).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModelStats {
    /// Meshes.
    pub meshes: usize,
    /// Vertices sent (all primitives).
    pub vertices: usize,
    /// DS polygons (triangles and quads) after primitive assembly.
    pub polygons: usize,
    /// Triangles drawn (quads split).
    pub triangles: usize,
    /// Wireframe edges (polygon outlines).
    pub edges: usize,
    /// Texels over all textures.
    pub texels: usize,
}

pub(crate) fn too_large(what: &'static str, count: usize, max: usize) -> RenderError {
    RenderError::TooLarge { what, count, max }
}

/// The size and data of one texture; returns its number of texels.
pub(crate) fn check_texture(index: usize, t: &RgbaTexture) -> Result<usize, RenderError> {
    let side = limits::MAX_TEXTURE_SIDE;
    if t.width == 0 || t.height == 0 || t.width > side || t.height > side {
        return Err(RenderError::TextureDims {
            index,
            name: t.name.clone(),
            width: t.width,
            height: t.height,
            max: side,
        });
    }
    // Sides are at most 1024: the products fit even a 32-bit usize.
    let texels = t.width as usize * t.height as usize;
    if t.rgba.len() != texels * 4 {
        return Err(RenderError::TextureData {
            index,
            name: t.name.clone(),
            width: t.width,
            height: t.height,
            actual: t.rgba.len(),
        });
    }
    Ok(texels)
}

/// Checks a model the way `Renderer::upload` does (indices, texture data sizes, [`limits`]) and
/// counts what it expands to, without a GPU. Counting is O(1) per primitive (closed forms), and each
/// limit is checked as the count grows, so a huge model is rejected early.
///
/// # Errors
/// An index out of range, texture data of the wrong size, or a count past [`limits`] (texture sides
/// against the DS's 1024; `Renderer::upload` also checks the device).
pub fn validate_model(model: &RenderModel) -> Result<ModelStats, RenderError> {
    let mut s = ModelStats {
        meshes: model.meshes.len(),
        ..ModelStats::default()
    };
    if s.meshes > limits::MAX_MESHES {
        return Err(too_large("meshes", s.meshes, limits::MAX_MESHES));
    }
    if model.textures.len() > limits::MAX_TEXTURES {
        return Err(too_large(
            "textures",
            model.textures.len(),
            limits::MAX_TEXTURES,
        ));
    }
    for (index, t) in model.textures.iter().enumerate() {
        let texels = check_texture(index, t)?;
        s.texels = s.texels.saturating_add(texels);
        if s.texels > limits::MAX_TOTAL_TEXELS {
            return Err(too_large("texels", s.texels, limits::MAX_TOTAL_TEXELS));
        }
    }
    for (i, m) in model.materials.iter().enumerate() {
        if let Some(t) = &m.texture
            && t.texture >= model.textures.len()
        {
            return Err(RenderError::BadTexture {
                material: i,
                texture: t.texture,
                count: model.textures.len(),
            });
        }
    }
    let mut primitives = 0usize;
    for (i, mesh) in model.meshes.iter().enumerate() {
        if mesh.material >= model.materials.len() {
            return Err(RenderError::BadMaterial {
                mesh: i,
                material: mesh.material,
                count: model.materials.len(),
            });
        }
        for p in &mesh.primitives {
            // Counted per primitive, empty ones included, so a model of millions of empty primitives is refused
            // as early as one of millions of vertices.
            primitives = primitives.saturating_add(1);
            if primitives > limits::MAX_PRIMITIVES {
                return Err(too_large("primitives", primitives, limits::MAX_PRIMITIVES));
            }
            let n = p.vertices.len();
            s.vertices = s.vertices.saturating_add(n);
            s.polygons = s.polygons.saturating_add(formula::polygon_count(p.kind, n));
            s.triangles = s
                .triangles
                .saturating_add(formula::triangle_count(p.kind, n));
            s.edges = s.edges.saturating_add(formula::edge_count(p.kind, n));
            if s.vertices > limits::MAX_VERTICES {
                return Err(too_large("vertices", s.vertices, limits::MAX_VERTICES));
            }
            if s.triangles > limits::MAX_TRIANGLES {
                return Err(too_large("triangles", s.triangles, limits::MAX_TRIANGLES));
            }
        }
    }
    Ok(s)
}
