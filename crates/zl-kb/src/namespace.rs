//! 命名空间与安全路径（G14 / K-A4 / D-20）。
//!
//! 命名空间是 `(主体, 名字)` 二元组：名字只在自己的主体目录下生效，
//! 任何跨主体的读写都在 [`authorize`] 处被拒，绝不靠路径拼接的「约定」来隔离。

use std::path::{Path, PathBuf};

use zl_principal::PrincipalId;
use zl_task::TaskId;

use crate::error::KbError;

/// 命名空间：归属主体加安全名字。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Namespace {
    /// 拥有者；只有它能读写这个命名空间。
    pub owner: PrincipalId,
    /// 名字；字符集见 [`valid_name`]。
    pub name: String,
}

/// 知识库能力。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KbCap {
    /// 只读。
    Read,
    /// 写入（插入 / 更新 / 删除）。
    Write,
}

impl KbCap {
    /// 中文名称，用于错误信息。
    pub fn label(self) -> &'static str {
        match self {
            KbCap::Read => "读取",
            KbCap::Write => "写入",
        }
    }
}

/// 判断名字是否只含安全字符。
///
/// 允许 ASCII 字母、数字、下划线、连字符，以及 U+4E00..=U+9FFF 的汉字；
/// 空串、`/`、`\`、`..`、控制字符、空格等一律不允许（D-20 的注入防线）。
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|ch| {
            ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ('\u{4E00}'..='\u{9FFF}').contains(&ch)
        })
}

/// 校验主体能否对命名空间执行操作。
///
/// 本函数只校验**归属**：能力（`KbRead` / `KbWrite`）由内核与 CLI 在调用
/// `zl-kb` 之前用 `zl_principal` 的授权表判定，知识库本身不持有主体表。
pub fn authorize(principal: PrincipalId, ns: &Namespace, cap: KbCap) -> Result<(), KbError> {
    if principal != ns.owner {
        return Err(KbError::Permission(format!(
            "{principal} 无权{}命名空间「{}」：它属于 {}",
            cap.label(),
            ns.name,
            ns.owner
        )));
    }
    Ok(())
}

/// 构造 JSONL 文件路径：`<数据根>/kb/<十进制主体号>/<命名空间>.jsonl`。
///
/// 名字先过 [`valid_name`]；不合法时返回 [`KbError::InvalidNamespace`]，
/// 绝不把未经校验的片段拼进路径。
pub fn jsonl_path(data_root: &Path, ns: &Namespace) -> Result<PathBuf, KbError> {
    if !valid_name(&ns.name) {
        return Err(KbError::InvalidNamespace(format!(
            "「{}」含有不允许出现在文件名里的字符；只接受字母、数字、下划线、连字符与汉字",
            ns.name
        )));
    }
    Ok(data_root.join("kb").join(ns.owner.get().to_string()).join(format!("{}.jsonl", ns.name)))
}

/// 导出目录：`<数据根>/exports/T-<任务号>/`。
pub fn export_dir(data_root: &Path, task: TaskId) -> PathBuf {
    data_root.join("exports").join(format!("T-{}", task.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 安全字符集覆盖字母数字下划线连字符与汉字() {
        for name in ["abc", "A1_b-2", "航班记录", "记录2026"] {
            assert!(valid_name(name), "{name} 应当合法");
        }
        for name in ["", "../etc", "a/b", "a\\b", "a b", "a.b", "a\u{0000}b"] {
            assert!(!valid_name(name), "{name} 必须被拒绝");
        }
    }

    #[test]
    fn 路径按十进制主体号分层且不拼接坏名字() {
        let ns = Namespace { owner: PrincipalId::new(0), name: "中文".to_string() };
        let path = jsonl_path(Path::new("/根"), &ns).expect("合法名字应当能构造路径");
        assert_eq!(path.file_name().and_then(|name| name.to_str()), Some("中文.jsonl"));
        let owner = path.parent().and_then(|parent| parent.file_name()).and_then(|name| name.to_str());
        assert_eq!(owner, Some("0"));
        assert!(path.parent().and_then(Path::parent).and_then(|parent| parent.file_name()).is_some_and(|name| name == "kb"));
        let bad = Namespace { owner: PrincipalId::new(1), name: "../逃逸".to_string() };
        assert!(jsonl_path(Path::new("/根"), &bad).is_err());
    }

    #[test]
    fn 跨主体读写都被拒() {
        let ns = Namespace { owner: PrincipalId::new(7), name: "s".to_string() };
        assert!(authorize(PrincipalId::new(7), &ns, KbCap::Read).is_ok());
        assert!(authorize(PrincipalId::new(7), &ns, KbCap::Write).is_ok());
        assert!(authorize(PrincipalId::new(8), &ns, KbCap::Read).is_err());
        assert!(authorize(PrincipalId::new(8), &ns, KbCap::Write).is_err());
    }
}
