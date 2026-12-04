//! 布局求解的单元测试：骨架、测量、几何产物与命中判定。

use super::*;
use om_core::DocumentEditor;

struct FixedMeasure {
    calls: usize,
}

impl TextMeasure for FixedMeasure {
    fn measure(&mut self, text: &str, _max_width: f32) -> Size {
        self.calls += 1;
        Size {
            width: text.chars().count() as f32 * 10.0,
            height: 20.0,
        }
    }
}

#[test]
fn right_tree_centers_parent_and_orders_siblings() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let first = editor.insert_topic(root, "甲").unwrap();
    let second = editor.insert_topic(root, "乙").unwrap();
    editor.insert_topic(first, "子").unwrap();
    let mut measure = FixedMeasure { calls: 0 };

    let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
    assert_eq!(layout.nodes.len(), 4);
    assert_eq!(layout.edges.len(), 3);
    assert!(layout.node(first).unwrap().rect.y < layout.node(second).unwrap().rect.y);
    assert!(layout.node(root).unwrap().rect.center_y() > layout.node(first).unwrap().rect.y);
    assert_eq!(layout.node(root).unwrap().subtree_bounds, layout.bounds);
}

#[test]
fn node_shape_grows_outer_box_and_is_recorded() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "分支").unwrap();
    let mut measure = FixedMeasure { calls: 0 };
    let base = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
    let base_rect = base.node(child).unwrap().rect;
    assert_eq!(base.node(child).unwrap().shape, NodeShape::Rect);

    editor.set_shape(child, NodeShape::Diamond).unwrap();
    let diamond = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
    let diamond_rect = diamond.node(child).unwrap().rect;
    assert_eq!(diamond.node(child).unwrap().shape, NodeShape::Diamond);
    assert!(diamond_rect.width > base_rect.width * 1.4);
    assert!(diamond_rect.height > base_rect.height * 1.4);

    // 下划线只加高，宽度不变
    editor.set_shape(child, NodeShape::Underline).unwrap();
    let underline = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
    let underline_rect = underline.node(child).unwrap().rect;
    assert!(underline_rect.height > base_rect.height);
    assert_eq!(underline_rect.width, base_rect.width);
}

#[test]
fn markers_labels_notes_and_links_reserve_space() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "分支").unwrap();
    let mut measure = FixedMeasure { calls: 0 };
    let base = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
    let base_rect = base.node(child).unwrap().rect;

    editor
        .set_markers(child, vec!["priority-1".into(), "star".into()])
        .unwrap();
    editor.set_notes(child, "备注".into()).unwrap();
    editor
        .set_hyperlink(child, Some("https://example.com".into()))
        .unwrap();
    let decorated = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
    let decorated_rect = decorated.node(child).unwrap().rect;
    assert_eq!(
        decorated_rect.width,
        base_rect.width + 2.0 * MARKER_SLOT + NOTE_ICON_SLOT + LINK_ICON_SLOT
    );
    assert_eq!(decorated_rect.height, base_rect.height);

    // 标签多占一行高度，宽度按标签文本撑开
    editor.set_labels(child, vec!["重要".into()]).unwrap();
    let labeled = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
    let labeled_rect = labeled.node(child).unwrap().rect;
    assert_eq!(labeled_rect.height, decorated_rect.height + 20.0);
    assert!(labeled_rect.width >= decorated_rect.width);
}

#[test]
fn retain_topics_drops_hidden_edges_and_recomputes_bounds() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let first = editor.insert_topic(root, "甲").unwrap();
    let second = editor.insert_topic(root, "乙").unwrap();
    editor.insert_topic(first, "甲子").unwrap();
    let mut measure = FixedMeasure { calls: 0 };
    let mut layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());

    let keep = BTreeSet::from([root, first]);
    layout.retain_topics(&keep);
    assert_eq!(layout.nodes.len(), 2);
    assert!(layout.node(second).is_none());
    assert_eq!(layout.edges.len(), 1);
    assert_eq!(layout.edges[0].to, first);
    let expected = layout
        .node(root)
        .unwrap()
        .rect
        .union(layout.node(first).unwrap().rect);
    assert_eq!(layout.bounds, expected);
}

#[test]
fn font_scale_grows_node_box() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "分支").unwrap();
    let mut measure = FixedMeasure { calls: 0 };
    let base = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
    let base_rect = base.node(child).unwrap().rect;
    editor
        .set_style(
            child,
            om_core::TopicStyle {
                font_scale: Some(1.5),
                ..om_core::TopicStyle::default()
            },
        )
        .unwrap();
    let scaled = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
    let scaled_rect = scaled.node(child).unwrap().rect;
    assert!(scaled_rect.width > base_rect.width);
    assert!(scaled_rect.height > base_rect.height);
}

#[test]
fn collapsed_subtrees_are_not_measured_or_placed() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "分支").unwrap();
    let leaf = editor.insert_topic(child, "叶子").unwrap();
    editor.set_collapsed(child, true).unwrap();
    let mut measure = FixedMeasure { calls: 0 };

    let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
    assert_eq!(measure.calls, 2);
    assert!(layout.node(leaf).is_none());
    assert_eq!(layout.edges.len(), 1);
    assert_eq!(layout.edges[0].to, child);
    assert_eq!(
        layout.node(child).unwrap().subtree_bounds,
        layout.node(child).unwrap().rect
    );
}

#[test]
fn layout_is_deterministic() {
    let mut editor = DocumentEditor::new("确定性");
    let root = editor.document().root();
    for title in ["甲", "乙", "丙"] {
        let branch = editor.insert_topic(root, title).unwrap();
        editor.insert_topic(branch, "叶子").unwrap();
    }
    let mut first_measure = FixedMeasure { calls: 0 };
    let mut second_measure = FixedMeasure { calls: 0 };
    let first = layout_right_tree(
        editor.document(),
        &mut first_measure,
        LayoutConfig::default(),
    );
    let second = layout_right_tree(
        editor.document(),
        &mut second_measure,
        LayoutConfig::default(),
    );
    assert_eq!(first, second);
}

#[test]
fn hit_test_finds_node_under_pointer_and_rejects_empty_space() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "子").unwrap();
    let mut measure = FixedMeasure { calls: 0 };
    let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());

    let rect = layout.node(child).unwrap().rect;
    let inside = [rect.x + rect.width * 0.5, rect.y + rect.height * 0.5];
    assert_eq!(layout.hit_test(inside), Some(child));
    assert_eq!(layout.hit_test([rect.right() + 10_000.0, rect.y]), None);
}

#[test]
fn screen_and_world_transforms_are_inverse() {
    let view = ViewState::new(2.0, [100.0, 50.0]);
    let viewport = [800.0, 600.0];
    let screen = view.world_to_screen([100.0, 50.0], viewport);
    assert_eq!(screen, [400.0, 300.0]);
    let back = view.screen_to_world([612.0, 44.0], viewport);
    let again = view.world_to_screen(back, viewport);
    assert!((again[0] - 612.0).abs() < 0.001);
    assert!((again[1] - 44.0).abs() < 0.001);
}

#[test]
fn minimap_fits_bounds_into_area_with_letterbox() {
    let map = Minimap::new(
        Rect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 100.0,
        },
        Rect {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 100.0,
        },
        0.0,
    )
    .expect("非退化包围盒");
    assert!((map.scale() - 0.5).abs() < 1e-6);
    // 图形高 50，在 100 高的区域里上下各留 25
    assert_eq!(map.world_to_map([0.0, 0.0]), [10.0, 45.0]);
    assert_eq!(map.world_to_map([200.0, 100.0]), [110.0, 95.0]);
    let center = map.world_to_map([100.0, 50.0]);
    assert!((center[0] - 60.0).abs() < 1e-4);
    assert!((center[1] - 70.0).abs() < 1e-4);
}

#[test]
fn minimap_map_point_round_trips_and_guards_empty_input() {
    let map = Minimap::new(
        Rect {
            x: -120.0,
            y: 40.0,
            width: 640.0,
            height: 360.0,
        },
        Rect {
            x: 0.0,
            y: 0.0,
            width: 180.0,
            height: 130.0,
        },
        8.0,
    )
    .expect("非退化包围盒");
    let world = [37.5, -12.25];
    let back = map.map_to_world(map.world_to_map(world));
    assert!((back[0] - world[0]).abs() < 1e-3);
    assert!((back[1] - world[1]).abs() < 1e-3);

    let viewport = Rect {
        x: 0.0,
        y: 0.0,
        width: 320.0,
        height: 180.0,
    };
    let mapped = map.world_rect_to_map(viewport);
    assert!(mapped.width > 0.0 && mapped.height > 0.0);
    assert!((mapped.x - map.world_to_map([0.0, 0.0])[0]).abs() < 1e-4);

    // 空文档包围盒 / 未布局的窗口都不该画小地图
    assert!(Minimap::new(Rect::default(), viewport, 0.0).is_none());
    assert!(Minimap::new(viewport, Rect::default(), 0.0).is_none());
}

fn three_siblings() -> (Document, Layout, TopicId, TopicId, TopicId) {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let a = editor.insert_topic(root, "甲").unwrap();
    let b = editor.insert_topic(root, "乙").unwrap();
    let c = editor.insert_topic(root, "丙").unwrap();
    let mut measure = FixedMeasure { calls: 0 };
    let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
    (editor.document().clone(), layout, a, b, c)
}

#[test]
fn drop_on_right_half_appends_as_child() {
    let (document, layout, a, b, _c) = three_siblings();
    let rect = layout.node(b).unwrap().rect;
    let point = [rect.x + rect.width * 0.8, rect.center_y()];
    assert_eq!(
        layout.resolve_drop(&document, a, point),
        Some(DropTarget {
            parent: b,
            index: 0
        })
    );
}

#[test]
fn drop_on_left_half_inserts_before_or_after_by_midline() {
    let (document, layout, a, b, _c) = three_siblings();
    let rect = layout.node(b).unwrap().rect;
    let above = [rect.x + rect.width * 0.2, rect.y + 1.0];
    let below = [rect.x + rect.width * 0.2, rect.bottom() - 1.0];
    assert_eq!(
        layout.resolve_drop(&document, a, above),
        Some(DropTarget {
            parent: document.root(),
            index: 1
        })
    );
    assert_eq!(
        layout.resolve_drop(&document, a, below),
        Some(DropTarget {
            parent: document.root(),
            index: 2
        })
    );
}

#[test]
fn drop_on_self_descendant_or_empty_space_is_rejected() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let parent = editor.insert_topic(root, "父").unwrap();
    let leaf = editor.insert_topic(parent, "子").unwrap();
    let mut measure = FixedMeasure { calls: 0 };
    let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
    let document = editor.document().clone();

    let own = layout.node(parent).unwrap().rect;
    assert_eq!(
        layout.resolve_drop(&document, parent, [own.x + 2.0, own.center_y()]),
        None
    );
    let child = layout.node(leaf).unwrap().rect;
    assert_eq!(
        layout.resolve_drop(&document, parent, [child.x + 2.0, child.center_y()]),
        None,
        "不能把父节点拖进自己的子树"
    );
    assert_eq!(
        layout.resolve_drop(&document, leaf, [90_000.0, 90_000.0]),
        None
    );
}

#[test]
fn floating_topics_are_placed_at_stored_center_with_their_subtree() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let branch = editor.insert_topic(root, "分支").unwrap();
    let floating = editor.insert_floating("浮动", [600.0, 300.0]).unwrap();
    let leaf = editor.insert_topic(floating, "浮动子").unwrap();
    let mut measure = FixedMeasure { calls: 0 };
    let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());

    assert_eq!(layout.nodes.len(), 4);
    let rect = layout.node(floating).unwrap().rect;
    assert!((rect.x + rect.width * 0.5 - 600.0).abs() < 0.01);
    assert!((rect.y + rect.height * 0.5 - 300.0).abs() < 0.01);
    // 浮动子树自己连线，树上的连线不受影响
    assert!(layout
        .edges
        .iter()
        .any(|edge| edge.from == floating && edge.to == leaf));
    assert!(layout
        .edges
        .iter()
        .any(|edge| edge.from == root && edge.to == branch));
    assert!(layout.bounds.right() >= rect.right());
    assert!(layout.bounds.y <= rect.y);
}

#[test]
fn topics_in_returns_intersecting_nodes_only() {
    let (document, layout, a, b, _c) = three_siblings();
    let a_rect = layout.node(a).unwrap().rect;
    let b_rect = layout.node(b).unwrap().rect;
    let region = Rect {
        x: a_rect.x - 1.0,
        y: a_rect.y - 1.0,
        width: a_rect.width + 2.0,
        height: b_rect.bottom() - a_rect.y + 2.0,
    };
    let mut ids = layout.topics_in(region);
    ids.sort();
    assert_eq!(ids, vec![a, b]);
    assert_eq!(document.topic_count(), 4);
}

#[test]
fn from_points_normalizes_drag_direction() {
    let rect = Rect::from_points([30.0, 50.0], [10.0, 20.0]);
    assert_eq!(
        rect,
        Rect {
            x: 10.0,
            y: 20.0,
            width: 20.0,
            height: 30.0,
        }
    );
}

#[test]
fn collapse_badge_only_exists_for_nodes_with_children() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let branch = editor.insert_topic(root, "分支").unwrap();
    let leaf = editor.insert_topic(branch, "叶子").unwrap();
    let mut measure = FixedMeasure { calls: 0 };
    let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
    let document = editor.document().clone();

    assert!(layout.collapse_badge(&document, root).is_some());
    assert!(layout.collapse_badge(&document, leaf).is_none());

    let badge = layout
        .collapse_badge(&document, branch)
        .expect("分支有子节点");
    let node = layout.node(branch).unwrap().rect;
    assert!((badge.center_y() - node.center_y()).abs() < 0.01);
    assert_eq!(
        layout.collapse_badge_hit(&document, [badge.x + 1.0, badge.y + 1.0], 0.0),
        Some(branch)
    );
    assert_eq!(
        layout.collapse_badge_hit(&document, [badge.x - 40.0, badge.y], 0.0),
        None
    );
}

fn branch_document() -> Document {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let first = editor.insert_topic(root, "甲").unwrap();
    let second = editor.insert_topic(root, "乙").unwrap();
    editor.insert_topic(first, "甲子").unwrap();
    editor.insert_topic(second, "乙子").unwrap();
    editor.document().clone()
}

#[test]
fn left_tree_mirrors_children_to_the_left() {
    let document = branch_document();
    let mut measure = FixedMeasure { calls: 0 };
    let layout = layout(
        &document,
        &mut measure,
        LayoutConfig::default(),
        LayoutKind::Left,
    );
    let root = layout.node(document.root()).expect("根节点已排布").rect;
    assert!((layout.bounds.x).abs() < 0.01, "向左树也要平移到原点");
    let children = document.topic(document.root()).unwrap().children.clone();
    for child in children {
        let rect = layout.node(child).unwrap().rect;
        assert!(rect.right() < root.x, "子节点应位于父节点左侧");
    }
    assert!(layout.edges.iter().all(|edge| edge.start[0] >= edge.end[0]));
}

#[test]
fn down_tree_stacks_children_under_a_centered_root() {
    let document = branch_document();
    let mut measure = FixedMeasure { calls: 0 };
    let layout = layout(
        &document,
        &mut measure,
        LayoutConfig::default(),
        LayoutKind::Down,
    );
    let root = layout.node(document.root()).unwrap().rect;
    let children = document.topic(document.root()).unwrap().children.clone();
    let mut left = f32::MAX;
    let mut right = f32::MIN;
    for child in &children {
        let rect = layout.node(*child).unwrap().rect;
        assert!(rect.y > root.bottom(), "子节点应位于父节点下方");
        left = left.min(rect.x);
        right = right.max(rect.right());
    }
    // 父节点在子节点块中水平居中
    assert!((root.center_x() - (left + right) * 0.5).abs() < 0.01);
    assert!(layout.edges.iter().all(|edge| edge.start[1] < edge.end[1]));
}

#[test]
fn up_tree_grows_upwards_and_keeps_badges_on_top() {
    let document = branch_document();
    let mut measure = FixedMeasure { calls: 0 };
    let layout = layout(
        &document,
        &mut measure,
        LayoutConfig::default(),
        LayoutKind::Up,
    );
    let root = layout.node(document.root()).unwrap().rect;
    let child = document.topic(document.root()).unwrap().children[0];
    assert!(layout.node(child).unwrap().rect.bottom() < root.y);
    let badge = layout
        .collapse_badge(&document, document.root())
        .expect("根节点有子节点");
    assert!((badge.center_x() - root.center_x()).abs() < 0.01);
    assert!(
        (badge.center_y() - root.y).abs() < 0.01,
        "向上树的徽标应贴在上边缘"
    );
}

#[test]
fn logic_and_org_charts_use_elbow_routing() {
    let document = branch_document();
    let mut measure = FixedMeasure { calls: 0 };
    let logic = layout(
        &document,
        &mut measure,
        LayoutConfig::default(),
        LayoutKind::LogicRight,
    );
    assert!(logic
        .edges
        .iter()
        .all(|edge| edge.routing == EdgeRouting::ElbowHorizontal));
    match logic.edges[0].geometry() {
        EdgeGeometry::Polyline(points) => assert_eq!(points.len(), 3),
        other => panic!("逻辑图应为折线，实际 {other:?}"),
    }

    let mut measure = FixedMeasure { calls: 0 };
    let org = layout(
        &document,
        &mut measure,
        LayoutConfig::default(),
        LayoutKind::OrgDown,
    );
    assert!(org
        .edges
        .iter()
        .all(|edge| edge.routing == EdgeRouting::ElbowVertical));
}

#[test]
fn fishbone_alternates_branches_and_exposes_spine() {
    let mut editor = DocumentEditor::new("鱼头");
    let root = editor.document().root();
    let above = editor.insert_topic(root, "上支").unwrap();
    let below = editor.insert_topic(root, "下支").unwrap();
    editor.insert_topic(above, "上支子").unwrap();
    let document = editor.document().clone();
    let mut measure = FixedMeasure { calls: 0 };
    let layout = layout(
        &document,
        &mut measure,
        LayoutConfig::default(),
        LayoutKind::Fishbone,
    );
    let root_rect = layout.node(root).unwrap().rect;
    let above_rect = layout.node(above).unwrap().rect;
    let below_rect = layout.node(below).unwrap().rect;
    assert!(above_rect.center_y() < root_rect.center_y());
    assert!(below_rect.center_y() > root_rect.center_y());
    assert!(above_rect.x > root_rect.right());
    let spine = layout.spine.expect("鱼骨图应有主干");
    assert!((spine.start[1] - root_rect.center_y()).abs() < 0.01);
    assert!(spine.end[0] > root_rect.right());
    assert!(layout
        .edges
        .iter()
        .filter(|edge| edge.from == root)
        .all(|edge| edge.routing == EdgeRouting::Straight));
}

#[test]
fn timeline_places_items_along_the_axis() {
    let mut editor = DocumentEditor::new("项目");
    let root = editor.document().root();
    let first = editor.insert_topic(root, "阶段一").unwrap();
    let second = editor.insert_topic(root, "阶段二").unwrap();
    editor.insert_topic(first, "阶段一子").unwrap();
    editor.insert_topic(second, "阶段二子").unwrap();
    let document = editor.document().clone();

    let mut measure = FixedMeasure { calls: 0 };
    let horizontal = layout(
        &document,
        &mut measure,
        LayoutConfig::default(),
        LayoutKind::TimelineHorizontal,
    );
    let axis_y = horizontal.node(root).unwrap().rect.center_y();
    let first_rect = horizontal.node(first).unwrap().rect;
    let second_rect = horizontal.node(second).unwrap().rect;
    assert!((first_rect.center_y() - axis_y).abs() < 0.01);
    assert!((second_rect.center_y() - axis_y).abs() < 0.01);
    assert!(second_rect.x > first_rect.x);
    assert!(horizontal
        .edges
        .iter()
        .filter(|edge| edge.from == root)
        .all(|edge| edge.routing == EdgeRouting::Straight));

    let mut measure = FixedMeasure { calls: 0 };
    let vertical = layout(
        &document,
        &mut measure,
        LayoutConfig::default(),
        LayoutKind::TimelineVertical,
    );
    let axis_x = vertical.node(root).unwrap().rect.center_x();
    let first_rect = vertical.node(first).unwrap().rect;
    let second_rect = vertical.node(second).unwrap().rect;
    assert!((first_rect.center_x() - axis_x).abs() < 0.01);
    assert!(second_rect.y > first_rect.y);
}

#[test]
fn every_layout_kind_is_deterministic() {
    let document = branch_document();
    for kind in LayoutKind::ALL {
        let mut first_measure = FixedMeasure { calls: 0 };
        let first = layout(&document, &mut first_measure, LayoutConfig::default(), kind);
        let mut second_measure = FixedMeasure { calls: 0 };
        let second = layout(
            &document,
            &mut second_measure,
            LayoutConfig::default(),
            kind,
        );
        assert_eq!(first, second, "{} 应可重复", kind.label());
        assert_eq!(first.kind, kind);
        assert!(first.bounds.width > 0.0 && first.bounds.height > 0.0);
    }
}

#[test]
fn drop_target_follows_layout_direction() {
    let document = branch_document();
    let mut measure = FixedMeasure { calls: 0 };
    let layout = layout(
        &document,
        &mut measure,
        LayoutConfig::default(),
        LayoutKind::Down,
    );
    let children = document.topic(document.root()).unwrap().children.clone();
    let target = children[1];
    let dragged = children[0];
    let rect = layout.node(target).unwrap().rect;
    let into_child = [rect.center_x(), rect.bottom() - 1.0];
    assert_eq!(
        layout.resolve_drop(&document, dragged, into_child),
        Some(DropTarget {
            parent: target,
            index: 1
        })
    );
    let before = [rect.x + 1.0, rect.y + 1.0];
    assert_eq!(
        layout.resolve_drop(&document, dragged, before),
        Some(DropTarget {
            parent: document.root(),
            index: 1
        })
    );
}

#[test]
fn branch_layout_override_changes_only_that_subtree() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let down_branch = editor.insert_topic(root, "向下分支").unwrap();
    let right_branch = editor.insert_topic(root, "向右分支").unwrap();
    let down_leaf = editor.insert_topic(down_branch, "向下子").unwrap();
    let right_leaf = editor.insert_topic(right_branch, "向右子").unwrap();
    editor
        .set_layout(down_branch, Some(LayoutKind::Down))
        .unwrap();
    let document = editor.document().clone();

    let mut measure = FixedMeasure { calls: 0 };
    let mixed = layout(
        &document,
        &mut measure,
        LayoutConfig::default(),
        LayoutKind::Right,
    );

    let down = mixed.node(down_branch).unwrap().rect;
    let down_child = mixed.node(down_leaf).unwrap().rect;
    assert!(
        down_child.y > down.bottom(),
        "覆盖为向下树的分支子节点在下方"
    );
    assert!((down_child.center_x() - down.center_x()).abs() < 0.01);

    let right = mixed.node(right_branch).unwrap().rect;
    let right_child = mixed.node(right_leaf).unwrap().rect;
    assert!(right_child.x > right.right(), "未覆盖的分支继续继承向右树");
    assert!((right_child.center_y() - right.center_y()).abs() < 0.01);

    assert_eq!(
        mixed.node(down_branch).unwrap().children_layout,
        LayoutKind::Down
    );
    assert_eq!(
        mixed.node(right_branch).unwrap().children_layout,
        LayoutKind::Right
    );
    assert_eq!(
        mixed.node(document.root()).unwrap().children_layout,
        LayoutKind::Right
    );

    // 同一父节点下的两棵子树不能互相压住
    assert!(!down.intersects(right_child));
    assert!(!right.intersects(down_child));

    // 徽标跟着分支自己的方向走
    let badge = mixed
        .collapse_badge(&document, down_branch)
        .expect("向下分支有子节点");
    assert!((badge.center_y() - down.bottom()).abs() < 0.01);

    // 混合结构同样可重复
    let mut measure = FixedMeasure { calls: 0 };
    let again = layout(
        &document,
        &mut measure,
        LayoutConfig::default(),
        LayoutKind::Right,
    );
    assert_eq!(mixed, again);
}

#[test]
fn post_process_builds_boundary_relationship_and_summary_geometry() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let first = editor.insert_topic(root, "甲").unwrap();
    let second = editor.insert_topic(root, "乙").unwrap();
    editor.insert_topic(first, "甲子").unwrap();
    editor.add_relationship(first, second, "关联").unwrap();
    editor.add_boundary(first, "分组").unwrap();
    editor
        .add_summary(root, vec![first, second], "概要")
        .unwrap();

    let mut measure = FixedMeasure { calls: 0 };
    let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());

    assert_eq!(layout.boundaries.len(), 1);
    let boundary = &layout.boundaries[0];
    let node = layout.node(first).unwrap();
    assert!(boundary.rect.x < node.rect.x);
    assert!(boundary.rect.right() > node.subtree_bounds.right());
    assert!(boundary.rect.bottom() > node.subtree_bounds.bottom());

    assert_eq!(layout.relationships.len(), 1);
    let relationship = &layout.relationships[0];
    assert!(relationship.start[0] >= node.rect.x);
    assert!(relationship.end[0] <= layout.node(second).unwrap().rect.right());
    let low = relationship.start[0].min(relationship.end[0]);
    let high = relationship.start[0].max(relationship.end[0]);
    assert!(relationship.label_anchor[0] >= low);
    assert!(relationship.label_anchor[0] <= high);

    assert_eq!(layout.summaries.len(), 1);
    let summary = &layout.summaries[0];
    assert_eq!(summary.children, vec![first, second]);
    assert!(summary.rect.x > layout.node(first).unwrap().rect.right());
    assert_eq!(summary.stems.len(), 2);
    assert!(summary.rect.right() <= layout.bounds.right());

    // 节点移动后外框与联系线需跟着重算
    editor.move_topic(second, first, 0).unwrap();
    let mut measure = FixedMeasure { calls: 0 };
    let relaid = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
    let new_boundary = &relaid.boundaries[0];
    assert!(new_boundary.rect.bottom() >= relaid.node(second).unwrap().rect.bottom());
}

#[test]
fn edges_crossing_a_node_become_detour_polylines() {
    let ids: Vec<TopicId> = (0..3).map(TopicId).collect();
    let mut nodes = BTreeMap::new();
    nodes.insert(
        ids[0],
        LayoutNode {
            id: ids[0],
            rect: Rect {
                x: 0.0,
                y: 40.0,
                width: 80.0,
                height: 30.0,
            },
            subtree_bounds: Rect {
                x: 0.0,
                y: 0.0,
                width: 80.0,
                height: 70.0,
            },
            children_layout: LayoutKind::Right,
            shape: NodeShape::default(),
            checklist_rows: Vec::new(),
        },
    );
    nodes.insert(
        ids[1],
        LayoutNode {
            id: ids[1],
            rect: Rect {
                x: 320.0,
                y: 40.0,
                width: 80.0,
                height: 30.0,
            },
            subtree_bounds: Rect {
                x: 320.0,
                y: 0.0,
                width: 80.0,
                height: 70.0,
            },
            children_layout: LayoutKind::Right,
            shape: NodeShape::default(),
            checklist_rows: Vec::new(),
        },
    );
    // 第三个节点正好挡在父子中间，连线必然压住它
    nodes.insert(
        ids[2],
        LayoutNode {
            id: ids[2],
            rect: Rect {
                x: 180.0,
                y: 30.0,
                width: 60.0,
                height: 50.0,
            },
            subtree_bounds: Rect {
                x: 180.0,
                y: 0.0,
                width: 60.0,
                height: 80.0,
            },
            children_layout: LayoutKind::Right,
            shape: NodeShape::default(),
            checklist_rows: Vec::new(),
        },
    );
    let mut edges = vec![LayoutEdge {
        from: ids[0],
        to: ids[1],
        start: [80.0, 55.0],
        end: [320.0, 55.0],
        routing: EdgeRouting::Horizontal,
        points: None,
    }];
    crate::solver::avoid_node_crossings(&nodes, &mut edges);
    let points = edges[0].points.as_ref().expect("应当改成绕行折线");
    assert!(points.len() >= 3);
    // 绕行点必须绕到被挡节点的上下两侧之外
    let pass_y = points[1][1];
    assert!(
        pass_y <= 30.0 - 7.0 || pass_y >= 80.0 + 7.0,
        "绕行高度要避开节点矩形：{pass_y}"
    );
}

#[test]
fn grid_index_finds_blockers_straddling_cell_boundaries() {
    let ids: Vec<TopicId> = (0..3).map(TopicId).collect();
    let node = |id: TopicId, x: f32, y: f32, width: f32, height: f32| LayoutNode {
        id,
        rect: Rect {
            x,
            y,
            width,
            height,
        },
        subtree_bounds: Rect {
            x,
            y,
            width,
            height,
        },
        children_layout: LayoutKind::Right,
        shape: NodeShape::default(),
        checklist_rows: Vec::new(),
    };
    let mut nodes = BTreeMap::new();
    nodes.insert(ids[0], node(ids[0], 0.0, 40.0, 80.0, 30.0));
    nodes.insert(ids[1], node(ids[1], 320.0, 40.0, 80.0, 30.0));
    // 挡路节点从 120 跨到 200，正好骑在网格 128 的边界上
    nodes.insert(ids[2], node(ids[2], 120.0, 30.0, 80.0, 50.0));
    let mut edges = vec![LayoutEdge {
        from: ids[0],
        to: ids[1],
        start: [80.0, 55.0],
        end: [320.0, 55.0],
        routing: EdgeRouting::Horizontal,
        points: None,
    }];
    crate::solver::avoid_node_crossings(&nodes, &mut edges);
    assert!(
        edges[0].points.is_some(),
        "跨格边界的挡路节点也必须被查出来"
    );
    // 反例：把挡路节点挪到离连线很远的地方，网格里没有候选，连线保持原样
    nodes.insert(ids[2], node(ids[2], 120.0, 900.0, 80.0, 50.0));
    let mut far = vec![LayoutEdge {
        from: ids[0],
        to: ids[1],
        start: [80.0, 55.0],
        end: [320.0, 55.0],
        routing: EdgeRouting::Horizontal,
        points: None,
    }];
    crate::solver::avoid_node_crossings(&nodes, &mut far);
    assert!(far[0].points.is_none(), "没挡住的连线不该被改");
}

/// 增量缓存不许改变结果：同一份文档，缓存版与冷启动版逐点对齐。
#[test]
fn cached_layout_equals_cold_layout_for_every_tree_kind() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let a = editor.insert_topic(root, "甲").unwrap();
    let b = editor.insert_topic(root, "乙").unwrap();
    editor.insert_topic(a, "甲一").unwrap();
    let b1 = editor.insert_topic(b, "乙一").unwrap();
    editor.insert_topic(b1, "乙一一").unwrap();
    let config = LayoutConfig::default();
    for kind in [
        LayoutKind::Right,
        LayoutKind::Left,
        LayoutKind::Down,
        LayoutKind::Up,
        LayoutKind::LogicRight,
        LayoutKind::OrgDown,
        LayoutKind::Fishbone,
        LayoutKind::TimelineHorizontal,
        LayoutKind::TimelineVertical,
    ] {
        let mut cache = LayoutCache::new();
        let mut warm_measure = FixedMeasure { calls: 0 };
        let first = layout_cached(
            editor.document(),
            &mut warm_measure,
            config,
            kind,
            &mut cache,
        );
        let mut again_measure = FixedMeasure { calls: 0 };
        let second = layout_cached(
            editor.document(),
            &mut again_measure,
            config,
            kind,
            &mut cache,
        );
        let mut cold_measure = FixedMeasure { calls: 0 };
        let cold = layout(editor.document(), &mut cold_measure, config, kind);
        assert_eq!(first.nodes, cold.nodes, "{kind:?} 首轮");
        assert_eq!(second.nodes, cold.nodes, "{kind:?} 缓存命中");
        assert_eq!(first.edges, cold.edges, "{kind:?} 首轮连线");
        assert_eq!(second.edges, cold.edges, "{kind:?} 缓存连线");
    }
}

/// 内容没动的分支不该再进文字排版：第二轮只测根节点。
#[test]
fn unchanged_branches_skip_remeasuring() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let a = editor.insert_topic(root, "甲").unwrap();
    let b = editor.insert_topic(root, "乙").unwrap();
    editor.insert_topic(a, "甲一").unwrap();
    editor.insert_topic(a, "甲二").unwrap();
    editor.insert_topic(b, "乙一").unwrap();
    editor.insert_topic(b, "乙二").unwrap();
    let topics = editor.document().topic_count();
    assert_eq!(topics, 7);
    let config = LayoutConfig::default();
    let mut cache = LayoutCache::new();

    let mut first = FixedMeasure { calls: 0 };
    layout_cached(
        editor.document(),
        &mut first,
        config,
        LayoutKind::Right,
        &mut cache,
    );
    assert_eq!(first.calls, topics, "首轮每个节点测一次");

    let mut second = FixedMeasure { calls: 0 };
    layout_cached(
        editor.document(),
        &mut second,
        config,
        LayoutKind::Right,
        &mut cache,
    );
    assert_eq!(second.calls, 1, "分支全命中，只剩根节点重测");
    assert_eq!(cache.block_count(), 2);
    assert_eq!(cache.cached_topic_count(), topics - 1);
}

/// 改一支只重排这一支，另一支仍命中缓存。
#[test]
fn editing_one_branch_only_remeasures_that_branch() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let a = editor.insert_topic(root, "甲").unwrap();
    let b = editor.insert_topic(root, "乙").unwrap();
    editor.insert_topic(a, "甲一").unwrap();
    editor.insert_topic(a, "甲二").unwrap();
    editor.insert_topic(b, "乙一").unwrap();
    editor.insert_topic(b, "乙二").unwrap();
    let config = LayoutConfig::default();
    let mut cache = LayoutCache::new();
    let mut warm = FixedMeasure { calls: 0 };
    layout_cached(
        editor.document(),
        &mut warm,
        config,
        LayoutKind::Right,
        &mut cache,
    );

    editor.set_title(b, "乙改".to_string()).unwrap();
    let mut after = FixedMeasure { calls: 0 };
    let layout_after = layout_cached(
        editor.document(),
        &mut after,
        config,
        LayoutKind::Right,
        &mut cache,
    );
    // 根 1 + 改动分支 3；另一支 3 个节点全部命中
    assert_eq!(after.calls, 4);
    let mut cold = FixedMeasure { calls: 0 };
    let expected = layout(editor.document(), &mut cold, config, LayoutKind::Right);
    assert_eq!(layout_after.nodes, expected.nodes);
}

/// 折叠、删除之后缓存要跟着失效，不能留住旧几何。
#[test]
fn cache_invalidates_on_collapse_and_prunes_deleted_branches() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let a = editor.insert_topic(root, "甲").unwrap();
    let b = editor.insert_topic(root, "乙").unwrap();
    editor.insert_topic(a, "甲一").unwrap();
    editor.insert_topic(b, "乙一").unwrap();
    let config = LayoutConfig::default();
    let mut cache = LayoutCache::new();
    let mut warm = FixedMeasure { calls: 0 };
    layout_cached(
        editor.document(),
        &mut warm,
        config,
        LayoutKind::Right,
        &mut cache,
    );
    assert_eq!(cache.block_count(), 2);

    editor.set_collapsed(a, true).unwrap();
    let mut collapsed_measure = FixedMeasure { calls: 0 };
    let collapsed = layout_cached(
        editor.document(),
        &mut collapsed_measure,
        config,
        LayoutKind::Right,
        &mut cache,
    );
    let mut cold = FixedMeasure { calls: 0 };
    assert_eq!(
        collapsed.nodes,
        layout(editor.document(), &mut cold, config, LayoutKind::Right).nodes
    );

    editor.set_collapsed(a, false).unwrap();
    editor.delete_topic(b).unwrap();
    let mut pruned = FixedMeasure { calls: 0 };
    layout_cached(
        editor.document(),
        &mut pruned,
        config,
        LayoutKind::Right,
        &mut cache,
    );
    assert_eq!(cache.block_count(), 1, "删掉的分支不能留在缓存里");
}

/// 并行避让（边数过阈值才启用）必须和串行逐字节一致：连排两遍几何不能有差异。
#[test]
fn parallel_detour_scan_stays_deterministic() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    // 40 条分支 × 55 个叶子 ≈ 2240 个节点，越过 2000 条边的并行阈值
    let mut made = 1usize;
    for branch in 0..40 {
        let id = editor.insert_topic(root, format!("分支 {branch}")).unwrap();
        made += 1;
        for leaf in 0..55 {
            editor
                .insert_topic(id, format!("叶子 {branch}-{leaf} 的中文标题"))
                .unwrap();
            made += 1;
        }
    }
    assert!(made > 2200);
    let config = LayoutConfig::default();
    let mut first_measure = FixedMeasure { calls: 0 };
    let first = layout(
        editor.document(),
        &mut first_measure,
        config,
        LayoutKind::Right,
    );
    let mut second_measure = FixedMeasure { calls: 0 };
    let second = layout(
        editor.document(),
        &mut second_measure,
        config,
        LayoutKind::Right,
    );
    assert!(first.edges.len() > 2000, "用例没有走到并行分支");
    assert_eq!(first.nodes, second.nodes);
    assert_eq!(first.edges, second.edges);
}

/// 增量排版（复用 `LayoutCache`）必须和冷排版的几何完全一致：
/// 11.81 起 UI 会按内容号/视图号跳排，一旦缓存签名漏掉某个会影响几何的字段，
/// 这里就会抓到“留着旧几何不放”。
#[test]
fn cached_layout_matches_cold_layout_after_mutations() {
    let mut rng = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = move || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let mut cache = LayoutCache::new();
    let mut known = vec![root];
    for round in 0..40 {
        match (next() % 4) as usize {
            0 | 1 => {
                let parent = known[(next() as usize) % known.len()];
                let title = format!("节点{round}-{}", next() % 100);
                if let Ok(id) = editor.insert_topic(parent, &title) {
                    known.push(id);
                }
            }
            2 => {
                let target = known[(next() as usize) % known.len()];
                editor
                    .set_title(target, format!("改名{round}-{}", next() % 50))
                    .unwrap();
            }
            _ => {
                if known.len() > 3 {
                    let index = 1 + (next() as usize) % (known.len() - 1);
                    let id = known[index];
                    editor.delete_topic(id).unwrap();
                    known.remove(index);
                }
            }
        }
        {
            // 删的是整棵子树，把已经不在文档里的 id 从取样表里剔掉
            let document = editor.document();
            known.retain(|id| document.topic(*id).is_some());
            if known.is_empty() {
                known.push(document.root());
            }
        }
        let mut warm_measure = FixedMeasure { calls: 0 };
        let warm = layout_cached(
            editor.document(),
            &mut warm_measure,
            LayoutConfig::default(),
            LayoutKind::Right,
            &mut cache,
        );
        let mut cold_measure = FixedMeasure { calls: 0 };
        let cold = layout(
            editor.document(),
            &mut cold_measure,
            LayoutConfig::default(),
            LayoutKind::Right,
        );
        assert_eq!(
            warm.nodes.len(),
            cold.nodes.len(),
            "第 {round} 轮节点数不一致"
        );
        assert_eq!(
            warm.edges.len(),
            cold.edges.len(),
            "第 {round} 轮连线数不一致"
        );
        for (id, node) in &cold.nodes {
            let warm_node = warm.nodes.get(id).expect("暖排版缺节点");
            assert!(
                (warm_node.rect.x - node.rect.x).abs() < 0.01
                    && (warm_node.rect.y - node.rect.y).abs() < 0.01
                    && (warm_node.rect.width - node.rect.width).abs() < 0.01
                    && (warm_node.rect.height - node.rect.height).abs() < 0.01,
                "第 {round} 轮节点 {id:?} 几何不一致：暖 {:?} / 冷 {:?}",
                warm_node.rect,
                node.rect
            );
        }
    }
}

#[test]
fn checklist_rows_add_height_and_keep_width() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let plain = editor.insert_topic(root, "甲").unwrap();
    let listed = editor.insert_topic(root, "甲").unwrap();
    editor
        .set_checklist(
            listed,
            vec![om_core::CheckItem::new("一"), om_core::CheckItem::new("二")],
        )
        .unwrap();
    let mut measure = FixedMeasure { calls: 0 };
    let config = LayoutConfig::default();
    let flat = measure_node(
        &mut measure,
        config,
        editor.document().topic(plain).unwrap(),
    );
    let tall = measure_node(
        &mut measure,
        config,
        editor.document().topic(listed).unwrap(),
    );
    assert!(tall.height > flat.height, "清单要撑高节点");
    assert!(tall.width >= flat.width, "清单不压窄正文");
    let mut probe = FixedMeasure { calls: 0 };
    let only = measure_node(&mut probe, config, editor.document().topic(listed).unwrap());
    assert_eq!(only, tall, "测量是纯函数");
    assert_eq!(probe.calls, 3, "标题一次 + 每行清单各一次");
}

#[test]
fn checklist_rows_are_clickable_inside_the_node() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let listed = editor.insert_topic(root, "清单").unwrap();
    editor
        .set_checklist(
            listed,
            vec![om_core::CheckItem::new("一"), om_core::CheckItem::new("二")],
        )
        .unwrap();
    let mut measure = FixedMeasure { calls: 0 };
    let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
    let node = layout.node(listed).unwrap();
    assert_eq!(node.checklist_rows.len(), 2);
    for row in &node.checklist_rows {
        assert!(row.x >= node.rect.x && row.right() <= node.rect.right());
        assert!(row.y >= node.rect.y && row.bottom() <= node.rect.bottom());
    }
    assert!(node.checklist_rows[1].y > node.checklist_rows[0].y);
}

#[test]
fn table_grows_height_and_width() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let plain = editor.insert_topic(root, "甲").unwrap();
    let tabled = editor.insert_topic(root, "甲").unwrap();
    editor
        .set_table(
            tabled,
            Some(om_core::Table::new(vec![
                vec!["阶段".to_owned(), "日期".to_owned()],
                vec!["需求".to_owned(), "3/1".to_owned()],
            ])),
        )
        .unwrap();
    let mut measure = FixedMeasure { calls: 0 };
    let config = LayoutConfig::default();
    let flat = measure_node(
        &mut measure,
        config,
        editor.document().topic(plain).unwrap(),
    );
    let tall = measure_node(
        &mut measure,
        config,
        editor.document().topic(tabled).unwrap(),
    );
    assert!(tall.height > flat.height, "表格要撑高节点");
    assert!(tall.width > flat.width + 60.0, "两列要撑宽节点");
}
