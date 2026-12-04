//! 导出倍率换算：把布局坐标整体放大，衍生尺寸交给 `prepare` 按 scale 处理。

use super::*;

/// 把布局坐标整体放大；字号、内边距、线宽、徽标等衍生尺寸在 `prepare` 里按 `scale` 处理。
pub(crate) fn scale_layout(layout: &Layout, scale: f32) -> Layout {
    let scale_rect = |rect: Rect| Rect {
        x: rect.x * scale,
        y: rect.y * scale,
        width: rect.width * scale,
        height: rect.height * scale,
    };
    Layout {
        nodes: layout
            .nodes
            .iter()
            .map(|(id, node)| {
                (
                    *id,
                    om_layout::LayoutNode {
                        id: node.id,
                        rect: scale_rect(node.rect),
                        subtree_bounds: scale_rect(node.subtree_bounds),
                        children_layout: node.children_layout,
                        shape: node.shape,
                        checklist_rows: node
                            .checklist_rows
                            .iter()
                            .map(|row| scale_rect(*row))
                            .collect(),
                    },
                )
            })
            .collect(),
        edges: layout
            .edges
            .iter()
            .map(|edge| om_layout::LayoutEdge {
                from: edge.from,
                to: edge.to,
                start: [edge.start[0] * scale, edge.start[1] * scale],
                end: [edge.end[0] * scale, edge.end[1] * scale],
                routing: edge.routing,
                points: edge.points.as_ref().map(|points| {
                    points
                        .iter()
                        .map(|point| [point[0] * scale, point[1] * scale])
                        .collect()
                }),
            })
            .collect(),
        bounds: scale_rect(layout.bounds),
        kind: layout.kind,
        spine: layout.spine.map(|spine| om_layout::Spine {
            start: [spine.start[0] * scale, spine.start[1] * scale],
            end: [spine.end[0] * scale, spine.end[1] * scale],
        }),
        boundaries: layout
            .boundaries
            .iter()
            .map(|boundary| om_layout::LayoutBoundary {
                id: boundary.id,
                topic: boundary.topic,
                rect: scale_rect(boundary.rect),
            })
            .collect(),
        relationships: layout
            .relationships
            .iter()
            .map(|relationship| om_layout::LayoutRelationship {
                id: relationship.id,
                from: relationship.from,
                to: relationship.to,
                start: [relationship.start[0] * scale, relationship.start[1] * scale],
                end: [relationship.end[0] * scale, relationship.end[1] * scale],
                control_1: [
                    relationship.control_1[0] * scale,
                    relationship.control_1[1] * scale,
                ],
                control_2: [
                    relationship.control_2[0] * scale,
                    relationship.control_2[1] * scale,
                ],
                label_anchor: [
                    relationship.label_anchor[0] * scale,
                    relationship.label_anchor[1] * scale,
                ],
            })
            .collect(),
        summaries: layout
            .summaries
            .iter()
            .map(|summary| om_layout::LayoutSummary {
                id: summary.id,
                parent: summary.parent,
                children: summary.children.clone(),
                rect: scale_rect(summary.rect),
                stems: summary
                    .stems
                    .iter()
                    .map(|stem| {
                        [
                            [stem[0][0] * scale, stem[0][1] * scale],
                            [stem[1][0] * scale, stem[1][1] * scale],
                        ]
                    })
                    .collect(),
            })
            .collect(),
    }
}
