#![expect(
    unreachable_pub,
    reason = "sibling modules call these; lib.rs re-exports the agent-facing types"
)]

//! A small node graph on the same grabs as the curve editor.
//!
//! A port is a point grab. A wire joins an output port to an input port. An
//! input holds one wire. The header of a node is a rectangle grab that moves it.

use crate::handles::{bezier, GrabKind, Ink, Target};
use crate::layout::Rect;
use crate::Segment;

const HEADER: f32 = 22.0;
const ROW: f32 = 18.0;
const NODE_W: f32 = 168.0;
const PORT_R: f32 = 7.0;
const TEXT: [f32; 3] = [0.86, 0.86, 0.84];
const HEADER_BG: [f32; 3] = [0.22, 0.24, 0.28];
const BODY: [f32; 3] = [0.16, 0.16, 0.18];
const WIRE: [f32; 3] = [0.78, 0.78, 0.72];

/// A connector. `output` is true when a wire may leave this port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub id: u32,
    pub name: &'static str,
    pub output: bool,
}

/// One node. `x` and `y` are pixels inside the graph leaf.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphNode {
    pub id: u32,
    pub title: &'static str,
    pub x: f32,
    pub y: f32,
    pub ports: Vec<Port>,
}

/// Nodes and the wires between their ports.
#[derive(Clone, Debug, PartialEq)]
pub struct Graph {
    pub nodes: Vec<GraphNode>,
    pub wires: Vec<(u32, u32)>,
}

impl Graph {
    /// Scale's X output plugged into Preview's value.
    #[must_use]
    pub fn demo() -> Self {
        Self {
            nodes: vec![
                GraphNode {
                    id: 301,
                    title: "Scale",
                    x: 24.0,
                    y: 28.0,
                    ports: vec![
                        Port {
                            id: 101,
                            name: "X",
                            output: true,
                        },
                        Port {
                            id: 102,
                            name: "Y",
                            output: true,
                        },
                        Port {
                            id: 103,
                            name: "Z",
                            output: true,
                        },
                    ],
                },
                GraphNode {
                    id: 302,
                    title: "Preview",
                    x: 280.0,
                    y: 56.0,
                    ports: vec![Port {
                        id: 201,
                        name: "Value",
                        output: false,
                    }],
                },
            ],
            wires: vec![(101, 201)],
        }
    }

    #[must_use]
    pub fn port(&self, id: u32) -> Option<&Port> {
        self.nodes
            .iter()
            .find_map(|node| node.ports.iter().find(|port| port.id == id))
    }

    #[must_use]
    pub fn node_pos(&self, id: u32) -> Option<[f32; 2]> {
        self.nodes
            .iter()
            .find(|node| node.id == id)
            .map(|node| [node.x, node.y])
    }

    pub fn set_node_pos(&mut self, id: u32, pos: [f32; 2]) -> bool {
        let Some(node) = self.nodes.iter_mut().find(|node| node.id == id) else {
            return false;
        };
        node.x = pos[0];
        node.y = pos[1];
        true
    }

    /// The output wired into `input`, if any.
    #[must_use]
    pub fn wire_into(&self, input: u32) -> Option<u32> {
        self.wires
            .iter()
            .find(|(_, into)| *into == input)
            .map(|(output, _)| *output)
    }

    /// Replace the wire into `input`. `None` clears it.
    ///
    /// Returns false when `input` is not an input, or `output` is not an output.
    pub fn set_wire(&mut self, input: u32, output: Option<u32>) -> bool {
        let Some(input_port) = self.port(input) else {
            return false;
        };
        if input_port.output {
            return false;
        }
        if let Some(output_id) = output {
            let Some(output_port) = self.port(output_id) else {
                return false;
            };
            if !output_port.output {
                return false;
            }
        }
        self.wires.retain(|(_, into)| *into != input);
        if let Some(output_id) = output {
            self.wires.push((output_id, input));
        }
        true
    }
}

/// Draw nodes and wires. Positions are offsets inside `content`.
#[must_use]
pub fn draw(graph: &Graph, content: Rect) -> Ink {
    let mut ink = Ink::default();
    for (output, input) in &graph.wires {
        if let (Some(from), Some(to)) = (
            port_center(graph, content, *output),
            port_center(graph, content, *input),
        ) {
            draw_wire(&mut ink, from, to);
        }
    }
    for node in &graph.nodes {
        draw_node(&mut ink, content, node);
    }
    ink
}

fn draw_node(ink: &mut Ink, content: Rect, node: &GraphNode) {
    let height = HEADER + ROW * row_span(node.ports.len());
    let rect = Rect {
        x: content.x + node.x,
        y: content.y + node.y,
        w: NODE_W,
        h: height,
    };
    ink.rect(rect, BODY);
    let header = Rect {
        x: rect.x,
        y: rect.y,
        w: rect.w,
        h: HEADER,
    };
    ink.rect(header, HEADER_BG);
    ink.label(node.title, header.x + 8.0, header.y + 3.0, TEXT);
    ink.targets
        .push(Target::rect(GrabKind::Node, node.id, header));
    for (index, port) in node.ports.iter().enumerate() {
        let y = rect.y + HEADER + row_span(index) * ROW + ROW * 0.5;
        let x = if port.output {
            rect.x + rect.w - 10.0
        } else {
            rect.x + 10.0
        };
        ink.rect(
            Rect {
                x: x - 4.0,
                y: y - 4.0,
                w: 8.0,
                h: 8.0,
            },
            TEXT,
        );
        let label_x = if port.output {
            rect.x + 8.0
        } else {
            rect.x + 20.0
        };
        ink.label(port.name, label_x, y - 6.0, TEXT);
        ink.targets
            .push(Target::point(GrabKind::Port, port.id, x, y, PORT_R));
    }
}

fn row_span(index: usize) -> f32 {
    match index {
        0 => 0.0,
        1 => 1.0,
        2 => 2.0,
        3 => 3.0,
        _ => 4.0,
    }
}

fn port_center(graph: &Graph, content: Rect, id: u32) -> Option<[f32; 2]> {
    for node in &graph.nodes {
        for (index, port) in node.ports.iter().enumerate() {
            if port.id != id {
                continue;
            }
            let y = content.y + node.y + HEADER + row_span(index) * ROW + ROW * 0.5;
            let x = if port.output {
                content.x + node.x + NODE_W - 10.0
            } else {
                content.x + node.x + 10.0
            };
            return Some([x, y]);
        }
    }
    None
}

fn draw_wire(ink: &mut Ink, from: [f32; 2], to: [f32; 2]) {
    let bend = ((to[0] - from[0]).abs() * 0.5).max(24.0);
    let p1 = [from[0] + bend, from[1]];
    let p2 = [to[0] - bend, to[1]];
    let mut u: f32 = 0.0;
    let mut previous = from;
    while u < 1.0 {
        u = (u + 0.125).min(1.0);
        let point = [
            bezier(u, from[0], p1[0], p2[0], to[0]),
            bezier(u, from[1], p1[1], p2[1], to[1]),
        ];
        ink.segments.push(Segment {
            a: previous,
            b: point,
            width: 2.0,
            color: WIRE,
        });
        previous = point;
    }
}
