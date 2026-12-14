//! QA 独立对抗向量（批次 3 / §9.1）：任务条 `TaskStrip` 全状态转移 + 阴性对照。
//!
//! 按设计 §3.5 状态转移表逐行自造向量；窗口标识取值刻意不同于工程师单测
//! （工程师用 WindowKey(1..=9)，本文件用 101/205/307/... 的稀疏离散值）。
//! 平台无关：不构造 `Window`、不读环境变量、无 unsafe，CI 可直接跑。
//! 所有测试名、注释、失败信息均为简体中文。

#![forbid(unsafe_code)]

use zhulong::window_tasks::{TaskStrip, MAX_TASKS};
use zl_platform::WindowKey;

// QA 自造稀疏标识，远离工程师夹具的 1..=9。
const 甲: WindowKey = WindowKey(101);
const 乙: WindowKey = WindowKey(205);
const 丙: WindowKey = WindowKey(307);
const 丁: WindowKey = WindowKey(419);
const 戊: WindowKey = WindowKey(503);
const 不存在: WindowKey = WindowKey(9999);

fn 造三任务() -> TaskStrip {
    let mut 条 = TaskStrip::new();
    assert!(条.open(甲));
    assert!(条.open(乙));
    assert!(条.open(丙));
    条
}

#[test]
fn 上限常量为九() {
    assert_eq!(MAX_TASKS, 9, "Alt+1..9 对应九个任务槽");
}

#[test]
fn 空任务条初值与默认构造一致() {
    let 条 = TaskStrip::new();
    assert!(条.is_empty());
    assert_eq!(条.len(), 0);
    assert_eq!(条.active(), None);
    assert!(条.keys().is_empty());
    assert_eq!(条, TaskStrip::default());
}

#[test]
fn open不夺active且新窗成为当前由显式focus达成() {
    // Y-1 裁定：`open A,B,C` 后 active 仍为 A；`focus` 才切换。
    let mut 条 = TaskStrip::new();
    assert!(条.open(甲));
    assert_eq!(条.active(), Some(甲), "首个登记自动成为当前");
    assert!(条.open(乙));
    assert!(条.open(丙));
    assert_eq!(条.keys(), vec![甲, 乙, 丙], "创建顺序必须保持");
    assert_eq!(条.active(), Some(甲), "后续登记不夺 active");
    assert!(条.focus(丙), "显式聚焦应成功");
    assert_eq!(条.active(), Some(丙), "新窗成为当前由循环显式 focus 达成");
}

#[test]
fn 重复登记返回假且全状态不变() {
    let mut 条 = 造三任务();
    let 初值 = 条.clone();
    assert!(!条.open(乙), "重复 key 必须返回 false");
    assert_eq!(条, 初值, "重复登记不得改动任何字段");
}

#[test]
fn 第十次登记返回假且全状态不变() {
    let mut 条 = TaskStrip::new();
    let 键组 = [101u64, 205, 307, 419, 503, 611, 727, 839, 941];
    for 值 in 键组 {
        assert!(条.open(WindowKey(值)), "第 {值} 个任务应登记成功");
    }
    assert_eq!(条.len(), MAX_TASKS);
    let 初值 = 条.clone();
    assert!(!条.open(WindowKey(1053)), "超出上限返回 false");
    assert_eq!(条, 初值, "越界登记不得改动任何字段");
}

#[test]
fn next按创建顺序循环并回绕() {
    let mut 条 = 造三任务();
    assert_eq!(条.active(), Some(甲));
    assert_eq!(条.next(), Some(乙), "A→B");
    assert_eq!(条.next(), Some(丙), "B→C");
    assert_eq!(条.next(), Some(甲), "C→A 回绕");
    assert_eq!(条.active(), Some(甲));
}

#[test]
fn nth命中与越界阴性对照() {
    let mut 条 = 造三任务();
    assert_eq!(条.nth(2), Some(乙), "nth(2) 命中第二个");
    assert_eq!(条.active(), Some(乙));
    let 初值 = 条.clone();
    assert_eq!(条.nth(0), None, "nth(0) 越界返回 None");
    assert_eq!(条, 初值, "nth(0) 越界不得改动任何字段");
    assert_eq!(条.nth(9), None, "nth(9) 超出当前长度返回 None");
    assert_eq!(条, 初值, "nth(9) 越界不得改动任何字段");
    assert_eq!(条.keys(), vec![甲, 乙, 丙], "越界 nth 后 keys() 全等初值");
    assert_eq!(条.active(), Some(乙), "越界 nth 后 active() 全等初值");
}

#[test]
fn close非当前任务保持当前() {
    let mut 条 = 造三任务();
    assert!(条.focus(乙));
    assert!(条.close(甲), "关非当前应成功");
    assert_eq!(条.keys(), vec![乙, 丙]);
    assert_eq!(条.active(), Some(乙), "关非当前不得改变当前任务");
}

#[test]
fn close当前中间任务取后一个() {
    let mut 条 = 造三任务();
    assert!(条.focus(乙));
    assert!(条.close(乙), "关当前中间应成功");
    assert_eq!(条.keys(), vec![甲, 丙], "后一个优先");
    assert_eq!(条.active(), Some(丙));
}

#[test]
fn close当前末尾任务回绕首个() {
    let mut 条 = 造三任务();
    assert!(条.focus(丙));
    assert!(条.close(丙), "关当前末尾应成功");
    assert_eq!(条.keys(), vec![甲, 乙]);
    assert_eq!(条.active(), Some(甲), "末尾关闭回绕首个");
}

#[test]
fn close最后一项后清空() {
    let mut 条 = TaskStrip::new();
    assert!(条.open(甲));
    assert!(条.close(甲));
    assert!(条.is_empty());
    assert_eq!(条.active(), None);
    assert_eq!(条.next(), None, "空集 next 为 None");
}

#[test]
fn close不存在与重复关闭均无副作用() {
    let mut 条 = 造三任务();
    let 初值 = 条.clone();
    assert!(!条.close(不存在), "关不存在返回 false");
    assert_eq!(条, 初值, "关不存在不得改动任何字段");
    assert_eq!(条.keys(), vec![甲, 乙, 丙], "关不存在不影响创建顺序");
    assert!(条.close(乙));
    assert!(!条.close(乙), "二次关闭返回 false");
    assert_eq!(条.keys(), vec![甲, 丙], "二次关闭不得再改动");
}

#[test]
fn focus不存在返回假且无副作用() {
    let mut 条 = 造三任务();
    let 初值 = 条.clone();
    assert!(!条.focus(不存在), "聚焦不存在返回 false");
    assert_eq!(条, 初值, "聚焦不存在不得改动任何字段");
    assert!(条.focus(乙));
    assert_eq!(条.active(), Some(乙), "聚焦已存在任务成功");
}

#[test]
fn 空集与单任务循环阴性对照() {
    let mut 条 = TaskStrip::new();
    assert_eq!(条.next(), None, "空集 next 为 None");
    assert!(条.open(甲));
    assert_eq!(条.next(), Some(甲), "单任务 next 回到自身");
    assert_eq!(条.active(), Some(甲));
}

#[test]
fn 全转换序列保持集合与当前同步() {
    // 复合序列：open→focus→next→nth→close→next，逐步核对 keys 与 active 同步。
    let mut 条 = TaskStrip::new();
    assert!(条.open(甲));
    assert!(条.open(乙));
    assert!(条.open(丙));
    assert!(条.open(丁));
    assert_eq!(条.active(), Some(甲));
    assert!(条.focus(丁));
    assert_eq!(条.active(), Some(丁));
    assert_eq!(条.next(), Some(甲), "末尾聚焦后 next 回绕首个");
    assert_eq!(条.nth(3), Some(丙));
    assert!(条.close(丙), "关当前中间");
    assert_eq!(条.active(), Some(丁), "关当前中间取后一个丁");
    assert_eq!(条.keys(), vec![甲, 乙, 丁]);
    assert_eq!(条.next(), Some(甲));
    assert_eq!(条.len(), 3);
}
