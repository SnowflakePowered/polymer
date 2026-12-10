use super::*;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Vertex {
    position: [f32; 2],
    color: [f32; 4],
    uv: [[f32; 2]; TEXTURE_SLOTS],
}

/// A texture slot's GPU texture and GX wrap modes.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Slot {
    pub(super) texture: Option<usize>,
    pub(super) wrap: [u8; 2],
}

pub(super) struct Draw {
    pub(super) blend: Blend,
    pub(super) slots: [Slot; TEXTURE_SLOTS],
    pub(super) vertices: std::ops::Range<u32>,
}

/// A quad: corners in clip space (top-left, top-right, bottom-left,
/// bottom-right), corner colors, texture coordinate sets, and inherited alpha.
pub(super) struct Quad<'a> {
    corners: [[f32; 2]; 4],
    colors: [[f32; 4]; 4],
    coordinates: Cow<'a, [[[f32; 2]; 4]]>,
    alpha: f32,
}

/// One frame's quads and the per-draw material state they use.
#[derive(Default)]
pub(super) struct Frame {
    pub(super) vertices: Vec<Vertex>,
    pub(super) materials: Vec<MaterialUniform>,
    pub(super) draws: Vec<Draw>,
}

/// An affine 2D transform `[a, b, c, d, tx, ty]` mapping (x, y) to
/// (a·x + c·y + tx, b·x + d·y + ty).
pub(super) type Affine = [f32; 6];

/// Where a pane draws: its banner and frame, its transform to layout space
/// with y pointing down, and its inherited alpha.
pub(super) struct Placement<'a> {
    banner: &'a WiiBanner,
    textures: &'a HashMap<String, usize>,
    frame: f32,
    transform: Affine,
    alpha: f32,
}

impl Placement<'_> {
    fn child(&self, state: &PaneState) -> Self {
        let [(sin_x, cos_x), (sin_y, cos_y), (sin_z, cos_z)] =
            state.rotation.map(|angle| angle.to_radians().sin_cos());
        let [scale_x, scale_y] = state.scale;
        let m00 = cos_z * cos_y * scale_x;
        let m01 = (cos_z * sin_y * sin_x - sin_z * cos_x) * scale_y;
        let m10 = sin_z * cos_y * scale_x;
        let m11 = (sin_z * sin_y * sin_x + cos_z * cos_x) * scale_y;
        let local = [
            m00,
            -m10,
            -m01,
            m11,
            state.translation[0],
            -state.translation[1],
        ];
        Self {
            banner: self.banner,
            textures: self.textures,
            frame: self.frame,
            transform: Frame::multiply(&self.transform, &local),
            alpha: self.alpha * (state.alpha / 255.0).clamp(0.0, 1.0),
        }
    }

    /// A pane-local rectangle `[x, y, width, height]` as a quad.
    fn quad<'c>(
        &self,
        [x, y, width, height]: [f32; 4],
        colors: [[f32; 4]; 4],
        coordinates: Cow<'c, [[[f32; 2]; 4]]>,
    ) -> Quad<'c> {
        let [view_x, view_y, view_width, view_height] = self.banner.viewport;
        let corners = [
            [x, y],
            [x + width, y],
            [x, y + height],
            [x + width, y + height],
        ]
        .map(|corner| {
            let [px, py] = Frame::apply(&self.transform, corner);
            [
                (px - view_x) / view_width * 2.0 - 1.0,
                1.0 - (py - view_y) / view_height * 2.0,
            ]
        });
        Quad {
            corners,
            colors,
            coordinates,
            alpha: self.alpha,
        }
    }

    /// The size of a material's first texture, which sizes window frames.
    fn texture_size(&self, material: u16) -> [f32; 2] {
        let layout = &self.banner.layout;
        layout
            .materials
            .get(usize::from(material))
            .and_then(|material| material.texture_references.first())
            .and_then(|reference| layout.textures.get(usize::from(reference.texture_index)))
            .and_then(|name| self.banner.textures.get(&name.to_ascii_lowercase()))
            .map_or([0.0; 2], |image| {
                [f32::from(image.width), f32::from(image.height)]
            })
    }
}

/// One piece of a window frame: the frame drawn, its rectangle, the corner its
/// texture is anchored to, whether the texture stretches from that corner
/// along the piece, and its GX texture flip.
pub(super) struct FramePiece {
    frame: usize,
    rect: [f32; 4],
    anchor: usize,
    stretch: bool,
    flip: u8,
}

impl FramePiece {
    /// Texture coordinates measured from the anchored corner in texels, so a
    /// clamped texture's inner edge stretches along the piece, then flipped.
    fn coordinates(&self, [texture_width, texture_height]: [f32; 2]) -> [[f32; 2]; 4] {
        let span = if self.stretch {
            [
                self.rect[2] / texture_width.max(1.0),
                self.rect[3] / texture_height.max(1.0),
            ]
        } else {
            [1.0; 2]
        };
        let u = if self.anchor % 2 == 1 {
            [1.0 - span[0], 1.0]
        } else {
            [0.0, span[0]]
        };
        let v = if self.anchor / 2 == 1 {
            [1.0 - span[1], 1.0]
        } else {
            [0.0, span[1]]
        };
        let corners = [[u[0], v[0]], [u[1], v[0]], [u[0], v[1]], [u[1], v[1]]];
        match self.flip {
            1 => corners.map(|[u, v]| [1.0 - u, v]),
            2 => corners.map(|[u, v]| [u, 1.0 - v]),
            3 => [corners[2], corners[0], corners[3], corners[1]],
            4 => corners.map(|[u, v]| [1.0 - u, 1.0 - v]),
            5 => [corners[1], corners[3], corners[0], corners[2]],
            _ => corners,
        }
    }
}

impl Frame {
    const IDENTITY: Affine = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    const WHITE: [[f32; 4]; 4] = [[255.0; 4]; 4];

    fn multiply(parent: &Affine, child: &Affine) -> Affine {
        [
            parent[0] * child[0] + parent[2] * child[1],
            parent[1] * child[0] + parent[3] * child[1],
            parent[0] * child[2] + parent[2] * child[3],
            parent[1] * child[2] + parent[3] * child[3],
            parent[0] * child[4] + parent[2] * child[5] + parent[4],
            parent[1] * child[4] + parent[3] * child[5] + parent[5],
        ]
    }

    fn apply(transform: &Affine, [x, y]: [f32; 2]) -> [f32; 2] {
        [
            transform[0] * x + transform[2] * y + transform[4],
            transform[1] * x + transform[3] * y + transform[5],
        ]
    }

    /// Lay out every visible pane at `frame`, in draw order.
    pub(super) fn build(banner: &WiiBanner, textures: &HashMap<String, usize>, frame: f32) -> Self {
        let mut built = Self::default();
        let root = Placement {
            banner,
            textures,
            frame,
            transform: Self::IDENTITY,
            alpha: 1.0,
        };
        for pane in &banner.layout.panes {
            built.pane(&root, pane);
        }
        built
    }

    fn pane(&mut self, parent: &Placement<'_>, pane: &Pane) {
        let state = parent.banner.timeline.pane(pane, parent.frame);
        if !state.visible || !parent.banner.shows(pane) {
            return;
        }
        let placement = parent.child(&state);
        let [width, height] = state.size;
        let anchor = |axis: u8| f32::from(axis.min(2)) * 0.5;
        let rect = [
            -width * anchor(pane.origin % 3),
            -height * anchor(pane.origin / 3),
            width,
            height,
        ];
        let colors = state.vertex_colors.unwrap_or(Self::WHITE);
        match &pane.kind {
            PaneKind::Picture(picture) => self.picture(&placement, rect, picture, colors),
            PaneKind::Window(window) => self.window(&placement, rect, window, colors),
            PaneKind::Text(text) => self.text(&placement, rect, text, colors),
            _ => {}
        }
        for child in &pane.children {
            self.pane(&placement, child);
        }
    }

    fn picture(
        &mut self,
        placement: &Placement<'_>,
        rect: [f32; 4],
        picture: &Picture,
        colors: [[f32; 4]; 4],
    ) {
        let quad = placement.quad(rect, colors, Cow::Borrowed(&picture.texture_coordinates));
        self.draw(placement, picture.material_index, &[quad], None);
    }

    /// NW4R window panes: the content quad shrunk by the frame and grown by its
    /// inflation, then one, four, or eight frame materials around it.
    fn window(
        &mut self,
        placement: &Placement<'_>,
        [x, y, width, height]: [f32; 4],
        window: &Window,
        colors: [[f32; 4]; 4],
    ) {
        let frames = &window.frames;
        let size = |index: usize| {
            frames.get(index).map_or([0.0; 2], |frame| {
                placement.texture_size(frame.material_index)
            })
        };
        let [left, right, top, bottom] = match frames.len() {
            1 => {
                let [width, height] = size(0);
                [width, width, height, height]
            }
            4 => [size(0)[0], size(3)[0], size(0)[1], size(3)[1]],
            8 => [size(4)[0], size(5)[0], size(6)[1], size(7)[1]],
            _ => [0.0; 4],
        };
        let [inflate_left, inflate_right, inflate_top, inflate_bottom] = window.inflation;
        let content = [
            x + left - inflate_left,
            y + top - inflate_top,
            width - left - right + inflate_left + inflate_right,
            height - top - bottom + inflate_top + inflate_bottom,
        ];
        let quad = placement.quad(
            content,
            colors,
            Cow::Borrowed(&window.content.texture_coordinates),
        );
        self.draw(placement, window.content.material_index, &[quad], None);
        let piece =
            |frame: usize, rect: [f32; 4], anchor: usize, stretch: bool, flip: Option<u8>| {
                FramePiece {
                    frame,
                    rect,
                    anchor,
                    stretch,
                    flip: flip.unwrap_or_else(|| frames.get(frame).map_or(0, |frame| frame.flip)),
                }
            };
        let (right_x, bottom_y) = (x + width - right, y + height - bottom);
        let pieces = match frames.len() {
            1 => vec![
                piece(0, [x, y, width - right, top], 0, true, Some(0)),
                piece(0, [right_x, y, right, height - bottom], 1, true, Some(1)),
                piece(
                    0,
                    [x + left, bottom_y, width - left, bottom],
                    3,
                    true,
                    Some(4),
                ),
                piece(0, [x, y + top, left, height - top], 2, true, Some(2)),
            ],
            4 => vec![
                piece(0, [x, y, width - right, top], 0, true, None),
                piece(1, [right_x, y, right, height - bottom], 1, true, None),
                piece(3, [x + left, bottom_y, width - left, bottom], 3, true, None),
                piece(2, [x, y + top, left, height - top], 2, true, None),
            ],
            8 => vec![
                piece(0, [x, y, left, top], 0, false, None),
                piece(1, [right_x, y, right, top], 0, false, None),
                piece(2, [x, bottom_y, left, bottom], 0, false, None),
                piece(3, [right_x, bottom_y, right, bottom], 0, false, None),
                piece(4, [x, y + top, left, height - top - bottom], 0, false, None),
                piece(
                    5,
                    [right_x, y + top, right, height - top - bottom],
                    0,
                    false,
                    None,
                ),
                piece(6, [x + left, y, width - left - right, top], 0, false, None),
                piece(
                    7,
                    [x + left, bottom_y, width - left - right, bottom],
                    0,
                    false,
                    None,
                ),
            ],
            _ => Vec::new(),
        };
        for piece in pieces {
            let Some(frame) = frames.get(piece.frame) else {
                continue;
            };
            let coordinates = vec![piece.coordinates(placement.texture_size(frame.material_index))];
            let quad = placement.quad(piece.rect, Self::WHITE, Cow::Owned(coordinates));
            self.draw(placement, frame.material_index, &[quad], None);
        }
    }

    /// Glyph quads from the pane's font, one draw per glyph sheet, colored top
    /// to bottom per glyph.
    fn text(
        &mut self,
        placement: &Placement<'_>,
        [x, y, width, height]: [f32; 4],
        text: &TextBox,
        colors: [[f32; 4]; 4],
    ) {
        let banner = placement.banner;
        let Some(name) = banner.layout.fonts.get(usize::from(text.font_index)) else {
            return;
        };
        let name = name.to_ascii_lowercase();
        let Some(font) = banner.fonts.get(&name) else {
            return;
        };
        let sheet = [
            f32::from(font.glyphs.width).max(1.0),
            f32::from(font.glyphs.height).max(1.0),
        ];
        let colors = [colors[0], colors[0], colors[2], colors[2]];
        let mut sheets = BTreeMap::<usize, Vec<Quad<'_>>>::new();
        for glyph in font.layout(text, [width, height]) {
            let [left, top, glyph_width, glyph_height] = glyph.source.map(f32::from);
            let [u0, v0] = [left / sheet[0], top / sheet[1]];
            let [u1, v1] = [
                (left + glyph_width) / sheet[0],
                (top + glyph_height) / sheet[1],
            ];
            let [dx, dy, dw, dh] = glyph.destination;
            let coordinates = vec![[[u0, v0], [u1, v0], [u0, v1], [u1, v1]]];
            sheets.entry(glyph.sheet).or_default().push(placement.quad(
                [x + dx, y + dy, dw, dh],
                colors,
                Cow::Owned(coordinates),
            ));
        }
        for (sheet, quads) in sheets {
            let texture = placement
                .textures
                .get(&WiiTarget::font_sheet(&name, sheet))
                .copied();
            self.draw(
                placement,
                text.material_index,
                &quads,
                Some(Slot {
                    texture,
                    wrap: [0; 2],
                }),
            );
        }
    }

    /// Draw `quads` with a material; `font` binds a glyph sheet to the first
    /// texture slot.
    fn draw(
        &mut self,
        placement: &Placement<'_>,
        material: u16,
        quads: &[Quad<'_>],
        font: Option<Slot>,
    ) {
        let banner = placement.banner;
        let Some(material) = banner.layout.materials.get(usize::from(material)) else {
            return;
        };
        let material_state = banner.timeline.material(material, placement.frame);
        let first = self.vertices.len() as u32;
        for quad in quads {
            self.vertices(material, &material_state, quad);
        }
        let mut slots = [Slot {
            texture: None,
            wrap: [0; 2],
        }; TEXTURE_SLOTS];
        for (index, reference) in material
            .texture_references
            .iter()
            .take(TEXTURE_SLOTS)
            .enumerate()
        {
            let name = material_state.textures[index]
                .and_then(|pattern| banner.timeline.textures().get(pattern))
                .or_else(|| {
                    banner
                        .layout
                        .textures
                        .get(usize::from(reference.texture_index))
                });
            slots[index] = Slot {
                texture: name
                    .and_then(|name| placement.textures.get(&name.to_ascii_lowercase()).copied()),
                wrap: [reference.wrap_s, reference.wrap_t],
            };
        }
        if let Some(font) = font {
            slots[0] = font;
        }
        self.materials.push(MaterialUniform::new(
            material,
            &material_state,
            font.is_some(),
        ));
        self.draws.push(Draw {
            blend: Blend::new(material),
            slots,
            vertices: first..self.vertices.len() as u32,
        });
    }

    fn vertices(&mut self, material: &Material, material_state: &MaterialState, quad: &Quad<'_>) {
        let coordinates = &quad.coordinates;
        let raster = |corner: usize| {
            let control = material.channel_control;
            let vertex = quad.colors[corner];
            let material_color = material_state.material_color;
            let color = if control.is_some_and(|control| control.color_material_source == 0) {
                material_color
            } else {
                vertex
            };
            let color_alpha = if control.is_some_and(|control| control.alpha_material_source == 0) {
                material_color[3]
            } else {
                vertex[3]
            };
            [
                color[0] / 255.0,
                color[1] / 255.0,
                color[2] / 255.0,
                color_alpha / 255.0 * quad.alpha,
            ]
        };
        let texture_coordinate = |corner: usize, generator: usize| {
            let Some(generator) = material.texture_coordinate_generators.get(generator) else {
                return coordinates.first().map_or([0.0; 2], |set| set[corner]);
            };
            let source = usize::from(generator.source.saturating_sub(TEXTURE_COORDINATE_BASE));
            let uv = coordinates
                .get(source)
                .or(coordinates.first())
                .map_or([0.0; 2], |set| set[corner]);
            let matrix = generator
                .matrix_source
                .checked_sub(TEXTURE_MATRIX_BASE)
                .map(|offset| usize::from(offset / 3));
            matrix
                .and_then(|index| material_state.texture_srts.get(index))
                .map_or(uv, |srt: &TextureSrt| srt.transform(uv))
        };
        for corner in [0, 1, 2, 2, 1, 3] {
            self.vertices.push(Vertex {
                position: quad.corners[corner],
                color: raster(corner),
                uv: std::array::from_fn(|generator| texture_coordinate(corner, generator)),
            });
        }
    }
}
