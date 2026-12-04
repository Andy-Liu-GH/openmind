//! 文档编辑错误的统一出口：未知节点/元素、根不可删、非法插入位置与非法移动。

use crate::*;
use std::error::Error;
use std::fmt;

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum CoreError {
    UnknownTopic(TopicId),
    UnknownElement(ElementId),
    CannotDeleteRoot,
    DuplicateTopic(TopicId),
    InvalidChildPosition,
    InvalidMove(TopicId),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTopic(id) => write!(f, "unknown topic {}", id.0),
            Self::UnknownElement(id) => write!(f, "unknown element {}", id.0),
            Self::CannotDeleteRoot => f.write_str("the root topic cannot be deleted"),
            Self::DuplicateTopic(id) => write!(f, "duplicate topic {}", id.0),
            Self::InvalidChildPosition => f.write_str("invalid child position"),
            Self::InvalidMove(id) => write!(f, "topic {} cannot be moved there", id.0),
        }
    }
}

impl Error for CoreError {}
