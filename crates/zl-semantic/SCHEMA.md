# 语义快照 v1 字段表

本文件是 `SemanticSnapshot` v1 的**字段真相来源**。`crates/zl-semantic/tests/snapshot_schema.rs`
直接读取下面的表格，逐项校验 `SemanticSnapshot::to_json()` 的键名、键序、类型与嵌套结构；
新增或改名字段时必须先改本表，再改实现。

## 约定

- `format_version` 恒为 `1`；顶层键序即下表无点号行的出现顺序。
- `[]` 表示数组元素；表中列出的元素字段取数组首项校验。
- `整数或空值` 对应 JSON `null` 或整数；`字符串或空值`、`对象或空值` 同理。
- `hidden_reason` 的稳定取值：`display_none`（`display:none`）、`visibility_hidden`（`visibility:hidden`）、
  `aria_hidden`（`aria-hidden="true"`）；未隐藏时为 `null`（D-22）。
- 标题除 `title` 文本外还带 `title_locator` 与 `title_hidden` / `title_hidden_reason`（D-27）。
- `extras[].fields` 是调用方提供的自由对象，本表只约束其存在与类型，不展开其内部键。
- `tables[].rows` 是字符串的二维数组，合并单元格只记录原文、不展开。

## 字段表

| 字段路径 | JSON 类型 | 必填 | 说明 |
| --- | --- | --- | --- |
| `format_version` | 整数 | 是 | 快照格式版本，恒为 1 |
| `doc` | 对象 | 是 | 文档引用 |
| `doc.task_id` | 整数 | 是 | 任务标识 |
| `doc.doc_id` | 整数 | 是 | 文档标识 |
| `doc.revision` | 整数 | 是 | DOM 变更计数 |
| `url` | 字符串 | 是 | 页面地址 |
| `title` | 字符串或空值 | 是 | 页面标题 |
| `title_locator` | 对象或空值 | 是 | 标题的 DOM 定位 |
| `title_locator.doc` | 整数 | 是 | 标题所属文档 |
| `title_locator.node` | 整数 | 是 | 标题节点 arena 下标 |
| `title_locator.revision` | 整数 | 是 | 标题定位的版本 |
| `title_locator.path` | 数组 | 是 | 标题的结构化路径 |
| `title_locator.path[]` | 对象 | 是 | 路径步骤 |
| `title_locator.path[].tag` | 字符串 | 是 | 元素标签名 |
| `title_locator.path[].index` | 整数 | 是 | 同名兄弟序号，从 0 起 |
| `title_hidden` | 布尔 | 是 | 标题是否隐藏 |
| `title_hidden_reason` | 字符串或空值 | 是 | 标题隐藏原因 |
| `landmarks` | 数组 | 是 | 地标分组 |
| `landmarks[]` | 对象 | 是 | 一条地标 |
| `landmarks[].kind` | 字符串 | 是 | 地标类别 |
| `landmarks[].label` | 字符串或空值 | 是 | 地标标签 |
| `landmarks[].node` | 对象 | 是 | 地标来源定位 |
| `landmarks[].node.doc` | 整数 | 是 | 所属文档 |
| `landmarks[].node.node` | 整数 | 是 | 节点 arena 下标 |
| `landmarks[].node.revision` | 整数 | 是 | 定位版本 |
| `landmarks[].node.path` | 数组 | 是 | 结构化路径 |
| `landmarks[].node.path[]` | 对象 | 是 | 路径步骤 |
| `landmarks[].node.path[].tag` | 字符串 | 是 | 元素标签名 |
| `landmarks[].node.path[].index` | 整数 | 是 | 同名兄弟序号 |
| `landmarks[].hidden` | 布尔 | 是 | 是否隐藏 |
| `landmarks[].hidden_reason` | 字符串或空值 | 是 | 隐藏原因 |
| `headings` | 数组 | 是 | 标题大纲分组 |
| `headings[]` | 对象 | 是 | 一条大纲标题 |
| `headings[].level` | 整数 | 是 | 标题层级 1..=6 |
| `headings[].text` | 字符串 | 是 | 标题文本 |
| `headings[].node` | 对象 | 是 | 大纲标题来源定位 |
| `headings[].node.doc` | 整数 | 是 | 所属文档 |
| `headings[].node.node` | 整数 | 是 | 节点 arena 下标 |
| `headings[].node.revision` | 整数 | 是 | 定位版本 |
| `headings[].node.path` | 数组 | 是 | 结构化路径 |
| `headings[].node.path[]` | 对象 | 是 | 路径步骤 |
| `headings[].node.path[].tag` | 字符串 | 是 | 元素标签名 |
| `headings[].node.path[].index` | 整数 | 是 | 同名兄弟序号 |
| `headings[].hidden` | 布尔 | 是 | 是否隐藏 |
| `headings[].hidden_reason` | 字符串或空值 | 是 | 隐藏原因 |
| `blocks` | 数组 | 是 | 正文块分组 |
| `blocks[]` | 对象 | 是 | 一个正文块 |
| `blocks[].kind` | 字符串 | 是 | 块类别的稳定写法 |
| `blocks[].text` | 字符串 | 是 | 块文本 |
| `blocks[].level` | 整数或空值 | 是 | 可选层级 |
| `blocks[].node` | 对象 | 是 | 正文块来源定位 |
| `blocks[].node.doc` | 整数 | 是 | 所属文档 |
| `blocks[].node.node` | 整数 | 是 | 节点 arena 下标 |
| `blocks[].node.revision` | 整数 | 是 | 定位版本 |
| `blocks[].node.path` | 数组 | 是 | 结构化路径 |
| `blocks[].node.path[]` | 对象 | 是 | 路径步骤 |
| `blocks[].node.path[].tag` | 字符串 | 是 | 元素标签名 |
| `blocks[].node.path[].index` | 整数 | 是 | 同名兄弟序号 |
| `blocks[].hidden` | 布尔 | 是 | 是否隐藏 |
| `blocks[].hidden_reason` | 字符串或空值 | 是 | 隐藏原因 |
| `links` | 数组 | 是 | 链接分组 |
| `links[]` | 对象 | 是 | 一条链接 |
| `links[].text` | 字符串 | 是 | 链接文本 |
| `links[].href` | 字符串 | 是 | 绝对化地址 |
| `links[].same_origin` | 布尔 | 是 | 是否同源 |
| `links[].rel` | 字符串 | 是 | rel 属性原文 |
| `links[].download` | 布尔 | 是 | 是否可下载 |
| `links[].node` | 对象 | 是 | 链接来源定位 |
| `links[].node.doc` | 整数 | 是 | 所属文档 |
| `links[].node.node` | 整数 | 是 | 节点 arena 下标 |
| `links[].node.revision` | 整数 | 是 | 定位版本 |
| `links[].node.path` | 数组 | 是 | 结构化路径 |
| `links[].node.path[]` | 对象 | 是 | 路径步骤 |
| `links[].node.path[].tag` | 字符串 | 是 | 元素标签名 |
| `links[].node.path[].index` | 整数 | 是 | 同名兄弟序号 |
| `links[].hidden` | 布尔 | 是 | 是否隐藏 |
| `links[].hidden_reason` | 字符串或空值 | 是 | 隐藏原因 |
| `forms` | 数组 | 是 | 表单分组 |
| `forms[]` | 对象 | 是 | 一个表单 |
| `forms[].action` | 字符串 | 是 | 提交地址 |
| `forms[].method` | 字符串 | 是 | 提交方法 |
| `forms[].fields` | 数组 | 是 | 字段列表 |
| `forms[].fields[]` | 对象 | 是 | 一个字段 |
| `forms[].fields[].name` | 字符串 | 是 | 字段名 |
| `forms[].fields[].field_type` | 字符串 | 是 | 控件类型 |
| `forms[].fields[].required` | 布尔 | 是 | 是否必填 |
| `forms[].fields[].placeholder` | 字符串或空值 | 是 | 占位提示 |
| `forms[].fields[].autocomplete` | 字符串或空值 | 是 | 自动填充提示 |
| `forms[].fields[].label` | 字符串或空值 | 是 | 关联标签文本 |
| `forms[].fields[].options` | 数组 | 是 | 选项列表 |
| `forms[].fields[].options[]` | 对象 | 是 | 一个选项 |
| `forms[].fields[].options[].value` | 字符串 | 是 | 选项值 |
| `forms[].fields[].options[].text` | 字符串 | 是 | 选项文本 |
| `forms[].fields[].node` | 对象 | 是 | 字段来源定位 |
| `forms[].fields[].node.doc` | 整数 | 是 | 所属文档 |
| `forms[].fields[].node.node` | 整数 | 是 | 节点 arena 下标 |
| `forms[].fields[].node.revision` | 整数 | 是 | 定位版本 |
| `forms[].fields[].node.path` | 数组 | 是 | 结构化路径 |
| `forms[].fields[].node.path[]` | 对象 | 是 | 路径步骤 |
| `forms[].fields[].node.path[].tag` | 字符串 | 是 | 元素标签名 |
| `forms[].fields[].node.path[].index` | 整数 | 是 | 同名兄弟序号 |
| `forms[].fields[].hidden` | 布尔 | 是 | 字段是否隐藏 |
| `forms[].fields[].hidden_reason` | 字符串或空值 | 是 | 字段隐藏原因 |
| `forms[].node` | 对象 | 是 | 表单来源定位 |
| `forms[].node.doc` | 整数 | 是 | 所属文档 |
| `forms[].node.node` | 整数 | 是 | 节点 arena 下标 |
| `forms[].node.revision` | 整数 | 是 | 定位版本 |
| `forms[].node.path` | 数组 | 是 | 结构化路径 |
| `forms[].node.path[]` | 对象 | 是 | 路径步骤 |
| `forms[].node.path[].tag` | 字符串 | 是 | 元素标签名 |
| `forms[].node.path[].index` | 整数 | 是 | 同名兄弟序号 |
| `forms[].hidden` | 布尔 | 是 | 是否隐藏 |
| `forms[].hidden_reason` | 字符串或空值 | 是 | 隐藏原因 |
| `tables` | 数组 | 是 | 表格分组 |
| `tables[]` | 对象 | 是 | 一个表格 |
| `tables[].headers` | 数组 | 是 | 表头文本 |
| `tables[].headers[]` | 字符串 | 是 | 一个表头单元格 |
| `tables[].rows` | 数组 | 是 | 字符串二维数组，不展开合并单元格 |
| `tables[].node` | 对象 | 是 | 表格来源定位 |
| `tables[].node.doc` | 整数 | 是 | 所属文档 |
| `tables[].node.node` | 整数 | 是 | 节点 arena 下标 |
| `tables[].node.revision` | 整数 | 是 | 定位版本 |
| `tables[].node.path` | 数组 | 是 | 结构化路径 |
| `tables[].node.path[]` | 对象 | 是 | 路径步骤 |
| `tables[].node.path[].tag` | 字符串 | 是 | 元素标签名 |
| `tables[].node.path[].index` | 整数 | 是 | 同名兄弟序号 |
| `tables[].hidden` | 布尔 | 是 | 是否隐藏 |
| `tables[].hidden_reason` | 字符串或空值 | 是 | 隐藏原因 |
| `images` | 数组 | 是 | 图片分组 |
| `images[]` | 对象 | 是 | 一张图片 |
| `images[].alt` | 字符串 | 是 | 替代文本 |
| `images[].src` | 字符串 | 是 | 图片地址 |
| `images[].width` | 字符串或空值 | 是 | 宽度属性原文 |
| `images[].height` | 字符串或空值 | 是 | 高度属性原文 |
| `images[].loading` | 字符串或空值 | 是 | 加载策略原文 |
| `images[].needs_paint` | 布尔 | 是 | 是否需要绘制后才能判断 |
| `images[].node` | 对象 | 是 | 图片来源定位 |
| `images[].node.doc` | 整数 | 是 | 所属文档 |
| `images[].node.node` | 整数 | 是 | 节点 arena 下标 |
| `images[].node.revision` | 整数 | 是 | 定位版本 |
| `images[].node.path` | 数组 | 是 | 结构化路径 |
| `images[].node.path[]` | 对象 | 是 | 路径步骤 |
| `images[].node.path[].tag` | 字符串 | 是 | 元素标签名 |
| `images[].node.path[].index` | 整数 | 是 | 同名兄弟序号 |
| `images[].hidden` | 布尔 | 是 | 是否隐藏 |
| `images[].hidden_reason` | 字符串或空值 | 是 | 隐藏原因 |
| `extras` | 数组 | 是 | 附加记录分组 |
| `extras[]` | 对象 | 是 | 一条附加记录 |
| `extras[].schema` | 字符串 | 是 | schema 名 |
| `extras[].fields` | 对象 | 是 | 自由字段对象，保持插入序 |
| `extras[].source` | 对象 | 是 | 记录来源 |
| `extras[].source.task_id` | 整数 | 是 | 来源任务 |
| `extras[].source.snapshot_id` | 字符串或空值 | 是 | 来源快照标识 |
| `extras[].source.url` | 字符串 | 是 | 来源地址 |
| `extras[].source.node` | 对象 | 是 | 来源节点定位 |
| `extras[].source.node.doc` | 整数 | 是 | 所属文档 |
| `extras[].source.node.node` | 整数 | 是 | 节点 arena 下标 |
| `extras[].source.node.revision` | 整数 | 是 | 定位版本 |
| `extras[].source.node.path` | 数组 | 是 | 结构化路径 |
| `extras[].source.node.path[]` | 对象 | 是 | 路径步骤 |
| `extras[].source.node.path[].tag` | 字符串 | 是 | 元素标签名 |
| `extras[].source.node.path[].index` | 整数 | 是 | 同名兄弟序号 |
| `extras[].source.extractor` | 字符串 | 是 | 提取器名称 |
| `extras[].source.extractor_version` | 字符串 | 是 | 提取器版本 |
| `extras[].node` | 对象 | 是 | 附加记录来源定位 |
| `extras[].node.doc` | 整数 | 是 | 所属文档 |
| `extras[].node.node` | 整数 | 是 | 节点 arena 下标 |
| `extras[].node.revision` | 整数 | 是 | 定位版本 |
| `extras[].node.path` | 数组 | 是 | 结构化路径 |
| `extras[].node.path[]` | 对象 | 是 | 路径步骤 |
| `extras[].node.path[].tag` | 字符串 | 是 | 元素标签名 |
| `extras[].node.path[].index` | 整数 | 是 | 同名兄弟序号 |
| `extras[].hidden` | 布尔 | 是 | 是否隐藏 |
| `extras[].hidden_reason` | 字符串或空值 | 是 | 隐藏原因 |
| `provenance` | 对象 | 是 | 提取溯源 |
| `provenance.extractor` | 字符串 | 是 | 提取器名称 |
| `provenance.extractor_version` | 字符串 | 是 | 提取器版本 |
| `provenance.model` | 字符串或空值 | 是 | 模型名称；本轮恒为 null |
| `provenance.time_ms` | 整数或空值 | 是 | 耗时；测试中恒为 null |
