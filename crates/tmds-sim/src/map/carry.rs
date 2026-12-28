//! See [`crate::carry`].

use super::{GRID, Mesh, MeshGrid, PieceParts, TrackId, TrackMap, TrackParts, Trigger};
use crate::carry::{In, Out};
use tmds_core::ghosts::TrackLayout;
use tmds_core::tracks::TriggerKind;

impl Mesh {
    fn carry(&self, out: &mut Out) {
        out.count(self.vertices.len());
        out.numbers(self.vertices.iter().flatten().copied());
        out.count(self.triangles.len());
        out.numbers(self.triangles.iter().flatten().map(|v| i32::from(*v)));
        out.numbers(self.surfaces.iter().copied());
        out.maybe(self.grid.as_ref(), |out, g| {
            out.numbers(g.cells);
            out.numbers(g.origin);
            g.per_unit.iter().for_each(|v| out.long(*v as u64));
            out.count(g.first.len());
            out.numbers(g.first.iter().map(|v| *v as i32));
            out.count(g.triangles.len());
            out.numbers(g.triangles.iter().map(|v| i32::from(*v)));
        });
    }

    fn carried(own: &mut In<'_>) -> Option<Self> {
        let corner = |own: &mut In<'_>| u16::try_from(own.number()?).ok();
        let vertices = own.list(In::numbers)?;
        let triangles = own.list(|own| Some([corner(own)?, corner(own)?, corner(own)?]))?;
        let surfaces = triangles
            .iter()
            .map(|_| own.number())
            .collect::<Option<_>>()?;
        let grid = own.maybe(|own| {
            Some(MeshGrid {
                cells: own.numbers()?,
                origin: own.numbers()?,
                per_unit: [own.long()? as i64, own.long()? as i64, own.long()? as i64],
                first: own.list(|own| Some(own.number()? as u32))?,
                triangles: own.list(corner)?,
            })
        })?;
        let mesh = Self {
            vertices,
            triangles,
            surfaces,
            grid,
        };
        mesh.check().ok()?;
        Some(mesh)
    }
}

impl Trigger {
    fn carry(&self, out: &mut Out) {
        out.number(match self.kind {
            TriggerKind::Finish => -1,
            TriggerKind::Checkpoint { number } => number.into(),
        });
        out.number(self.piece.into());
        out.numbers(self.centre);
        out.numbers(self.normal);
        out.numbers([self.distance, self.radius]);
        out.frame(&self.undo);
    }

    fn carried(own: &mut In<'_>) -> Option<Self> {
        Some(Self {
            kind: match own.number()? {
                -1 => TriggerKind::Finish,
                n => TriggerKind::Checkpoint {
                    number: n.try_into().ok()?,
                },
            },
            piece: own.small()?,
            centre: own.numbers()?,
            normal: own.numbers()?,
            distance: own.number()?,
            radius: own.number()?,
            undo: own.frame()?,
        })
    }
}

impl TrackMap {
    /// As the parts that it can be made of again: what is worked out from them stays here.
    pub(crate) fn carry(&self, out: &mut Out) -> Option<()> {
        out.number(self.environment.index() as i32);
        out.numbers([self.laps, self.multilap.into()]);
        out.numbers([
            i32::try_from(self.checkpoint_count).ok()?,
            self.start.into(),
        ]);
        out.count(self.pieces.len());
        for (i, p) in self.pieces.iter().enumerate() {
            out.number(p.id.into());
            out.numbers(p.cell);
            let own = self.grid.iter().enumerate();
            let own = own.filter(|(_, piece)| usize::from(**piece) == i);
            let cells: Vec<i32> = own.map(|(at, _)| at as i32).collect();
            out.count(cells.len());
            out.numbers(cells);
            let bodies = self
                .bodies
                .get(usize::from(p.bodies.start)..usize::from(p.bodies.end))?;
            out.count(bodies.len());
            for b in bodies {
                out.numbers([b.mesh_name.into(), b.mesh.into()]);
                out.frame(&b.place);
            }
            out.maybe(p.respawn.as_ref(), Out::frame);
            out.number(p.is_ring.into());
            out.maybe(p.checkpoint_number, |out, n| out.number(n.into()));
        }
        out.count(self.meshes.len());
        self.meshes.iter().for_each(|m| m.carry(out));
        out.count(self.triggers.len());
        self.triggers.iter().for_each(|t| t.carry(out));
        out.maybe(self.id.as_ref(), |out, id| {
            out.bytes(id.layout.bytes());
            out.maybe(id.name.as_ref(), |out, n| out.bytes(n.as_bytes()));
            out.numbers([id.is_platform.into(), id.balloon.into()]);
        });
        Some(())
    }

    pub(crate) fn carried(own: &mut In<'_>) -> Option<Self> {
        let environment = own.environment()?;
        let (laps, multilap) = (own.small()?, own.yes()?);
        let (checkpoint_count, start) = (own.small()?, own.small()?.into());
        let pieces = own.list(|own| {
            Some(PieceParts {
                id: own.small()?,
                cell: own.numbers()?,
                cells: own.list(|own| {
                    let at = own.number()?;
                    Some([at / GRID % GRID, at / GRID / GRID, at % GRID])
                })?,
                bodies: own.list(|own| {
                    // Only which of them have the same name matters.
                    let name = own.number()?.to_string();
                    Some((name, own.number()?.try_into().ok()?, own.frame()?))
                })?,
                respawn: own.maybe(In::frame)?,
                is_ring: own.yes()?,
                checkpoint_number: own.maybe(In::small)?,
            })
        })?;
        let parts = TrackParts {
            environment,
            laps,
            multilap,
            checkpoint_count,
            pieces,
            meshes: own.list(Mesh::carried)?,
            triggers: own.list(Trigger::carried)?,
            start,
            id: own.maybe(|own| {
                Some(TrackId {
                    layout: TrackLayout::parse(&own.bytes()?)?,
                    name: own.maybe(|own| String::from_utf8(own.bytes()?).ok())?,
                    is_platform: own.yes()?,
                    balloon: own.small()?,
                })
            })?,
        };
        Self::from_parts(parts).ok()
    }
}
