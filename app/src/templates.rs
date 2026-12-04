//! 内置模板：从一套现成骨架新建文档，省掉面对空白画布的第一步。
//!
//! 模板只决定「节点标题与层级」和少量示例属性（清单/表格），样式走文档默认值，
//! 建好后就是普通文档：可以随便改、可以存盘、撤销栈从第一个编辑开始。

use om_core::{CheckItem, Document, DocumentEditor, Table};

/// 模板里预置的示例属性：建完就能在画布上看到清单勾选框与表格网格怎么用。
struct Extras {
    branch: &'static str,
    checklist: &'static [(&'static str, bool)],
    table: Option<(&'static [&'static str], &'static [&'static [&'static str]])>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TemplateKind {
    Meeting,
    Project,
    Reading,
    Weekly,
}

impl TemplateKind {
    pub const ALL: [Self; 4] = [Self::Meeting, Self::Project, Self::Reading, Self::Weekly];

    pub fn label(self) -> &'static str {
        match self {
            Self::Meeting => "会议纪要",
            Self::Project => "项目拆解",
            Self::Reading => "读书笔记",
            Self::Weekly => "周计划",
        }
    }

    /// 模板骨架：根标题 + 一级分支；分支可再带一层要点。
    fn spec(
        self,
    ) -> (
        &'static str,
        &'static [(&'static str, &'static [&'static str])],
    ) {
        match self {
            Self::Meeting => (
                "会议纪要",
                &[
                    ("会议信息", &["时间 / 地点", "参会人", "主持人"]),
                    ("议题", &["议题一", "议题二"]),
                    ("结论与决议", &[]),
                    ("待办", &["负责人 / 截止时间"]),
                ],
            ),
            Self::Project => (
                "项目拆解",
                &[
                    ("目标", &["成功标准"]),
                    ("范围", &["做什么", "不做什么"]),
                    ("里程碑", &["第一阶段", "第二阶段", "交付验收"]),
                    ("风险", &["风险与应对"]),
                ],
            ),
            Self::Reading => (
                "读书笔记",
                &[
                    ("书籍信息", &["书名 / 作者", "读完时间"]),
                    ("核心观点", &["观点一", "观点二"]),
                    ("金句摘录", &[]),
                    ("我的思考", &["能用到哪里"]),
                ],
            ),
            Self::Weekly => (
                "本周计划",
                &[
                    ("重要且紧急", &[]),
                    ("重要不紧急", &[]),
                    ("例行事务", &[]),
                    ("本周复盘", &["做成了什么", "卡在哪里"]),
                ],
            ),
        }
    }

    /// 模板里挂的示例清单与表格：只挂一个分支，避免一新建就到处是示例数据。
    fn extras(self) -> Option<Extras> {
        match self {
            Self::Meeting => Some(Extras {
                branch: "待办",
                checklist: &[
                    ("会前发出议程", true),
                    ("确认决议与负责人", false),
                    ("会后分发纪要", false),
                ],
                table: Some((
                    &["议题", "主讲", "时长"],
                    &[
                        &["议题一", "待定", "20 分钟"],
                        &["议题二", "待定", "30 分钟"],
                    ],
                )),
            }),
            Self::Project => Some(Extras {
                branch: "里程碑",
                checklist: &[("需求冻结", true), ("开发完成", false), ("交付验收", false)],
                table: Some((
                    &["阶段", "交付物", "周次"],
                    &[
                        &["第一阶段", "方案评审", "第 2 周"],
                        &["第二阶段", "可用版本", "第 6 周"],
                        &["验收", "验收报告", "第 8 周"],
                    ],
                )),
            }),
            Self::Weekly => Some(Extras {
                branch: "重要且紧急",
                checklist: &[
                    ("今天必须推进的一件事", false),
                    ("等外部回复的阻塞项", false),
                ],
                table: None,
            }),
            Self::Reading => Some(Extras {
                branch: "核心观点",
                checklist: &[],
                table: Some((
                    &["观点", "依据 / 出处"],
                    &[&["观点一", "第 1 章"], &["观点二", "第 3 章"]],
                )),
            }),
        }
    }

    /// 生成模板文档；层级与 `spec` 一致，空分支保持为空以便直接输入，
    /// 示例清单与表格挂在 `extras` 指定的分支上（一次编辑写入，撤销栈起点仍是空文档）。
    pub fn build(self) -> Document {
        let (root, branches) = self.spec();
        let mut editor = DocumentEditor::new(root);
        let root_id = editor.document().root();
        for (branch, leaves) in branches {
            let Ok(branch_id) = editor.insert_topic(root_id, *branch) else {
                continue;
            };
            for leaf in *leaves {
                let _ = editor.insert_topic(branch_id, *leaf);
            }
        }
        if let Some(extras) = self.extras() {
            let target = editor
                .document()
                .topics()
                .find(|topic| topic.title == extras.branch)
                .map(|topic| topic.id);
            if let Some(branch_id) = target {
                if !extras.checklist.is_empty() {
                    let items = extras
                        .checklist
                        .iter()
                        .map(|(text, done)| CheckItem {
                            text: (*text).to_owned(),
                            done: *done,
                        })
                        .collect();
                    let _ = editor.set_checklist(branch_id, items);
                }
                if let Some((header, rows)) = extras.table {
                    let mut cells: Vec<Vec<String>> =
                        vec![header.iter().map(|cell| (*cell).to_owned()).collect()];
                    cells.extend(
                        rows.iter()
                            .map(|row| row.iter().map(|cell| (*cell).to_owned()).collect()),
                    );
                    let _ = editor.set_table(branch_id, Some(Table::new(cells)));
                }
            }
        }
        editor.document().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_has_branches_under_root() {
        for kind in TemplateKind::ALL {
            let document = kind.build();
            let root = document.root();
            let branches = &document.topic(root).unwrap().children;
            assert!(branches.len() >= 3, "{} 至少要有三个一级分支", kind.label());
            // 分支标题都不为空，且至少有一层子要点
            let has_leaves = branches
                .iter()
                .any(|id| !document.topic(*id).unwrap().children.is_empty());
            assert!(has_leaves, "{} 需要至少一层要点", kind.label());
        }
    }

    #[test]
    fn templates_carry_sample_checklist_and_table() {
        for kind in TemplateKind::ALL {
            let document = kind.build();
            let has_extras = document
                .topics()
                .any(|topic| !topic.checklist.is_empty() || topic.table.is_some());
            assert!(has_extras, "{} 要预置清单或表格示例", kind.label());
        }
        // 会议纪要：待办挂三条清单，第一条已完成
        let meeting = TemplateKind::Meeting.build();
        let backlog = meeting
            .topics()
            .find(|topic| topic.title == "待办")
            .expect("待办分支");
        assert_eq!(backlog.checklist.len(), 3);
        assert!(backlog.checklist[0].done && !backlog.checklist[2].done);
        // 项目拆解：里程碑带表头 + 三行数据
        let project = TemplateKind::Project.build();
        let milestone = project
            .topics()
            .find(|topic| topic.title == "里程碑")
            .expect("里程碑分支");
        let table = milestone.table.as_ref().expect("里程碑表格");
        assert_eq!(table.rows.len(), 4, "表头 + 三行");
        assert_eq!(table.rows[1][0], "第一阶段");
        assert_eq!(table.rows[0][1], "交付物");
        // 周计划：重要且紧急挂两条待办
        let weekly = TemplateKind::Weekly.build();
        let urgent = weekly
            .topics()
            .find(|topic| topic.title == "重要且紧急")
            .expect("分支");
        assert_eq!(urgent.checklist.len(), 2);
    }

    #[test]
    fn template_document_is_plain_editable() {
        let document = TemplateKind::Meeting.build();
        let mut app = crate::MindMapApp::from_document(document);
        let root = app.document().root();
        let branch = app.document().topic(root).unwrap().children[0];
        app.select(branch).unwrap();
        app.input_text("改过的标题").unwrap();
        app.commit_edit().unwrap();
        assert_eq!(app.document().topic(branch).unwrap().title, "改过的标题");
    }
}
