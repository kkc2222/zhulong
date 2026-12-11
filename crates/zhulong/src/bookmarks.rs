//! 本地收藏：JSON 落盘与精确去重（纯逻辑 + 文件 IO，零新依赖）。
//!
//! 文件形态固定为 `{"version":1,"items":[{"display":"..."}]}`，
//! `zl-json` 的对象保持插入序，因此同一输入写出的字节始终一致。
//! 本模块继承 `zhulong` crate 根的 `#![forbid(unsafe_code)]`。

use std::path::{Path, PathBuf};

use zl_json::{parse, to_string, Value};

/// 收藏文件名（位于数据目录下）。
const BOOKMARK_FILE: &str = "bookmarks.json";

/// 一条收藏：仅存显示文本（去重键），复用 `Location::display()` 的原文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    /// 收藏位置的显示文本。
    pub display: String,
}

/// 默认路径 `data_dir()/bookmarks.json`；`data_dir()` 缺失时返回中文错误。
pub fn bookmark_path() -> Result<PathBuf, String> {
    zl_platform::data_dir()
        .map(|dir| dir.join(BOOKMARK_FILE))
        .map_err(|error| format!("无法写入收藏：数据目录不可用：{error}"))
}

/// 读回收藏列表。
///
/// - 文件不存在 → `(空列表, None)`；
/// - 好数据 → `(列表, None)`；
/// - 坏数据（非法语法、缺 `items`、类型错误）→ `(空列表, Some(中文原因))`。
///
/// 任何情况下都不 panic，提示中带文件路径与原因。
pub fn load_bookmarks(path: &Path) -> (Vec<Bookmark>, Option<String>) {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (Vec::new(), None),
        Err(error) => {
            return (Vec::new(), Some(format!("无法读取收藏文件 {}：{error}", path.display())));
        }
    };
    let root = match parse(&text) {
        Ok(root) => root,
        Err(error) => {
            return (Vec::new(), Some(format!("收藏文件已损坏（{}）：{error}", path.display())));
        }
    };
    let values = match root.get("items").and_then(Value::as_array) {
        Some(values) => values,
        None => {
            return (Vec::new(), Some(format!("收藏文件已损坏（{}）：缺少 items 数组", path.display())));
        }
    };
    let mut items = Vec::with_capacity(values.len());
    for (index, value) in values.iter().enumerate() {
        let display = value.get("display").and_then(Value::as_str).ok_or_else(|| {
            format!("收藏文件已损坏（{}）：第 {} 项缺少 display 字符串", path.display(), index + 1)
        });
        match display {
            Ok(display) => items.push(Bookmark { display: display.to_string() }),
            Err(error) => return (Vec::new(), Some(error)),
        }
    }
    (items, None)
}

/// 写盘：先序列化为稳定字节再写；失败返回带路径与原因的中文错误。
pub fn save_bookmarks(path: &Path, items: &[Bookmark]) -> Result<(), String> {
    let mut root = Value::object();
    root.insert("version", Value::Int(1));
    let values: Vec<Value> = items
        .iter()
        .map(|item| {
            let mut entry = Value::object();
            entry.insert("display", Value::String(item.display.clone()));
            entry
        })
        .collect();
    root.insert("items", Value::Array(values));
    let bytes = to_string(&root);
    std::fs::write(path, bytes.as_bytes())
        .map_err(|error| format!("无法写入收藏 {}：{error}", path.display()))
}

/// 去重切换：`display` 精确相等命中即移除并返回 `false`；否则追加并返回 `true`。
///
/// 保持加入顺序；按 C9 不做 URL 规范化（大小写、尾斜杠差异视为不同条目）。
pub fn toggle_bookmark(items: &mut Vec<Bookmark>, display: &str) -> bool {
    if let Some(position) = items.iter().position(|item| item.display == display) {
        items.remove(position);
        false
    } else {
        items.push(Bookmark { display: display.to_string() });
        true
    }
}
