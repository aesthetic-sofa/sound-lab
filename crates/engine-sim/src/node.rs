//! Where pipes meet: a small volume with a mass, an energy and a
//! momentum of its own, every pipe's end a face of it.
//!
//! What crosses each face is the same HLLC solution as between two cells
//! of a pipe, the volume's speed taken along that pipe's axis. So a pulse
//! from one cylinder goes on into the collector and back up the other
//! primaries as their areas have it, and a stream that enters along the
//! axis draws on its neighbours, as a narrow merge does. Nothing is lost
//! but what the mixing makes into heat.

use crate::ends::{Face, Flux};
use crate::gas::{Gas, R};
use crate::pipe::hllc;

/// A pipe's end at a node: its area and the way it points, from the pipe
/// into the node.
#[derive(Clone, Copy, Debug)]
pub struct Port {
    pub area: f64,
    pub way: [f64; 3],
}

pub struct Node {
    ports: Vec<Port>,
    volume: f64,
    mass: f64,
    momentum: [f64; 3],
    energy: f64,
    burnt: f64,
    t: f64,
    /// What comes in and goes out in the step under way.
    gains: [f64; 6],
}

impl Node {
    pub fn new(ports: Vec<Port>, volume: f64, still: crate::ends::Still) -> Self {
        let mass = still.p * volume / (R * still.t);
        Self { ports, volume, mass, momentum: [0.0; 3], energy: mass * Gas::<f64>::mix(still.y).energy(still.t), burnt: mass * still.y, t: still.t, gains: [0.0; 6] }
    }

    pub fn inside(&self) -> crate::ends::Still {
        crate::ends::Still { p: self.mass * R * self.t / self.volume, t: self.t, y: (self.burnt / self.mass).clamp(0.0, 1.0) }
    }

    pub fn holds(&self) -> (f64, f64) {
        (self.mass, self.energy)
    }

    /// What goes through port `k`, whose pipe's end is at `w`, out of the
    /// pipe; kept for `step`.
    pub fn meet(&mut self, k: usize, w: Face) -> Flux {
        let port = self.ports[k];
        let here = self.inside();
        let rho = self.mass / self.volume;
        let along = (0..3).map(|d| self.momentum[d] * port.way[d]).sum::<f64>() / self.mass;
        let f = hllc([w.rho, w.u, w.p, w.y], [rho, along, here.p, here.y]);
        let flux = Flux { mass: f[0] * port.area, momentum: f[1] * port.area, energy: f[2] * port.area, burnt: f[3] * port.area, p: here.p };
        self.gains[0] += flux.mass;
        self.gains[1] += flux.energy;
        self.gains[2] += flux.burnt;
        for d in 0..3 {
            // (Less what the node's own pressure pushes back with: at rest nothing is gained.)
            self.gains[3 + d] += (flux.momentum - here.p * port.area) * port.way[d];
        }
        flux
    }

    /// Be as another node is, this one's volume full of it.
    pub fn follow(&mut self, other: &Node) {
        let share = self.volume / other.volume;
        (self.mass, self.energy, self.burnt, self.t) = (other.mass * share, other.energy * share, other.burnt * share, other.t);
        self.momentum = other.momentum.map(|m| m * share);
    }

    /// Gas let in (kg/s), its heat and its burnt share with it, from a
    /// side where it has lost its speed.
    pub fn feed(&mut self, mass: f64, energy: f64, burnt: f64) {
        self.gains[0] += mass;
        self.gains[1] += energy;
        self.gains[2] += burnt;
    }

    pub fn step(&mut self, dt: f64) {
        let g = std::mem::take(&mut self.gains);
        self.mass = (self.mass + g[0] * dt).max(1e-9);
        self.energy += g[1] * dt;
        self.burnt = (self.burnt + g[2] * dt).clamp(0.0, self.mass);
        for d in 0..3 {
            self.momentum[d] += g[3 + d] * dt;
        }
        // What moves across the way out runs against the wall there, which sends it back as a wave (pressure
        // rho c u) until it is at rest.
        let out = self.ports.last().expect("a node has pipes").way;
        let along: f64 = (0..3).map(|d| self.momentum[d] * out[d]).sum();
        let sides: f64 = 0.5 * self.ports.iter().map(|p| p.area).sum::<f64>();
        let keeps = (-dt * (1.35 * R * self.t).sqrt() * sides / self.volume).exp();
        for d in 0..3 {
            self.momentum[d] = along * out[d] + keeps * (self.momentum[d] - along * out[d]);
        }
        let moving = self.momentum.iter().map(|m| m * m).sum::<f64>() / (2.0 * self.mass * self.mass);
        self.t = Gas::<f64>::mix(self.burnt / self.mass).temperature(self.energy / self.mass - moving, self.t).clamp(100.0, 4000.0);
    }
}
