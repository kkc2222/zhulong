# 烛龙分发版重建与真机验证记录（2026-12-12）

## 1. 背景与范围

用户选择「真机验证与分发版更新」。目标：把分发版二进制从 2026-12-08/09 的旧版同步到最新代码（含 M0–M8 + 四组增强 + 内核渲染缺口补齐），在本机环境做可做的真机验证，并如实登记环境不具备的验证项。

本轮**不改功能**，只做：文案订正（2 处过时描述）+ release 重建 + dist 同步 + 真机自检 + 文档记录。

## 2. 分发明细

| 项 | 旧值（2026-12-08/09） | 新值（2026-12-12） |
| --- | --- | --- |
| `dist/zhulong.exe` | 4,391,511 字节 | 4,539,734 字节（sha256 `b98a957b…`） |
| `dist/烛龙浏览器.exe` | 4,391,511 字节 | 同上（与 zhulong.exe 同一二进制） |
| `dist/zhulong-script.exe` | 9,621,501 字节 | 9,622,415 字节（sha256 `f6394f66…`） |
| `dist/zhulong-mcp.exe` | 3,300,192 字节 | 3,326,760 字节（本轮新增同步） |
| `dist/examples/` | 13 个文件 | 同步仓库最新示例 |
| `dist/使用说明.txt` | 初始版（12-08） | 全量重写，覆盖新增能力 |

`dist/` 由 `.gitignore` 排除、不入库（打包产物，用 `cargo build --release` 重新生成），符合既有约定。二进制 SHA256 已核对 `target/release/` 与 `dist/` 逐字节一致。

## 3. 源码文案订正（2 处，纯文案零行为变更）

1. `crates/zhulong/src/main.rs:43-44`：`--help` 原写「只支持 TrueType 轮廓……CFF 轮廓的 .otf 当前不支持」，与 M3 已完成 CFF/CID-keyed CFF 解析的事实矛盾。改为「支持 TrueType .ttf/.ttc 以及 CFF/CID-keyed CFF .otf；中文 CFF 字体的真机显示仍待国产 OS 验证」。
2. `crates/zhulong/src/lib.rs:121`：字体格式不支持时的提示原写「内核当前只支持 TrueType（glyf）轮廓，……这类 CFF 轮廓需要 M3 的 P03 支持」，P03 早已完成。改为「内核支持 TrueType 与 CFF/CID-keyed CFF 轮廓，但该候选的格式无法解析」。测试断言的前缀「字体格式暂不支持」保持不变，`font_render` 2/2、`qa_m1_cli` 7/7 均通过。

另订正 README 两处过时描述：字体回退链（第三组已实现 `FontFallbackChain`，需显式装配）与 GUI 增量（第二组已接通 `render_incremental`），原写作「未实现/仍走全量」。

## 4. 本机真机验证（实测）

| 验证项 | 命令 / 方法 | 结果 |
| --- | --- | --- |
| 真实窗口上屏 | `cargo test -p zhulong --test window_smoke -- --ignored` | **1/1 通过**（桌面会话真实绘制后读回像素比对） |
| headless 首页渲染 | `dist/zhulong.exe open examples/index.html --headless --out …` | 成功，PNG 头合法 |
| 表格页渲染 | `dist/zhulong.exe render examples/m2-table.html --width 800 --out …` | 成功，800×720，解析+样式+布局+绘制 11.0 ms |
| JS 引擎（Boa） | `dist/zhulong.exe open examples/m6b/js_smoke.html --headless --engine boa --out …` | 成功，处理 2 段脚本、失败 0、跳过 0 |
| HTTPS 公网 | `dist/zhulong.exe open https://example.com --headless --out …` | 成功，走系统信任链 |
| 产物区分性 | 四个冒烟 PNG 的 SHA256 两两不同 | 确认真实渲染不同内容，非空白/重复画面 |
| CFF 规范夹具 | `cargo test -p zl-text --test cff_otto --test qa_m3_p03_impl` | 9/9 + 9/9 通过 |

## 5. 环境不具备的验证（如实登记，不谎报）

| 项 | 环境事实 | 结论 |
| --- | --- | --- |
| **中文 CFF 真机显示（R31/N21）** | 本机 `C:\Windows\Fonts` 共 152 个字体文件、**0 个 `.otf`**，10 个 `.ttc` 均为 TrueType 轮廓（msyh/simsun/msjh 等）；无 Linux/国产 OS 桌面环境 | 本机只能验证「按 OpenType 规范构造的 CFF 字节可解析」（规范夹具 18/18 通过），**无法验证** Noto CJK / 思源黑体等真实中文 CFF 字体的加载与显示。需在 ≥1 台国产 OS 桌面机单独排期 |
| 非 Windows 平台窗口 | 仅 Windows GNU 工具链；X11 后端未实现（P11） | 无法在本机验证 |
| 代理 | 用户裁定不做 | 不验证 |

## 6. 结论

分发版已同步到最新代码，本机可做的真机验证全部通过；中文 CFF 真机显示因环境不具备（0 个 OTF、无国产 OS）明确登记为待验证项，不以规范夹具通过冒充真机验证。本轮源码改动仅 2 处过时文案，零行为变更，全量测试基线保持 2461/0/6（见 `docs/03-progress.md`）。
