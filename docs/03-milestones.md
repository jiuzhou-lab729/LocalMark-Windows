# LocalMark 里程碑

依据一页速览整理。各阶段独立验收，M0 技术验证通过，已进入 M1 编辑内核开发。完整原始设计文档和 v1 七条验收细则尚未提供。

## 不变量

- Windows 10/11 x64 原生程序。应用无账号、授权、网络请求、遥测和更新。远程图片只展示 alt 和 URL。禁止 WebView、Chromium、HTTP 传输库、图床、同步、协作、插件市场与 Typora CSS 兼容。
- 编辑面与预览面合一。仅光标所在块显示带高亮的源码，离开立即渲染。行为、菜单、快捷键和默认主题观感为硬要求，不逐像素比对。
- Markdown 源文本唯一。编辑只替换源文本范围。视图由源文、光标、模式投影生成，渲染只消费 ViewModel。切换块不入撤销栈，IME 上屏一次算一步。
- Cargo 工作区逐步引入纯逻辑 core、highlight、theme、export、platform 和 app。core 不访问文件系统或平台 API。门禁包括字节往返属性测试、insta 快照、性能基准、禁用依赖检查。截图不进 CI。

## 阶段出口

| 关 | 范围与验收 |
| --- | --- |
| M0 | [窗口与 DPI、中文 IME、混合排版、文件拖放与位图](M0.md) 四项技术验证通过，继续使用 GPUI。记录中列出了单屏模拟和同窗口拖放的覆盖范围。 |
| M1 | ropey、comrak、块编辑与撤销、标题段落列表引用代码及分隔线。后台全量解析校验 revision，保留旧渲染，内容哈希与序列 LCS 保持块身份。重放编辑字节一致，1 MB 键入到帧不超过 16 ms。 |
| M2 | GFM、任务列表、脚注跳转、可点击 TOC、常显淡色 front matter、syntect 与 two-face、跨块选区、查找替换与大纲。表格整块等宽源码，显示对齐不改文，Tab 跳格并在末格加行。HTML 仅原生渲染 sub sup kbd mark u s br img a details summary center，其他标签按源码显示。重解析不超过 50 ms。 |
| M3 | 文件树、快速打开、最近文件、回收站、外部改动重载或覆盖。复制源码、粘贴纯文本，位图与拖入图片写入 ./assets/时间戳-短哈希.扩展名，相对路径空格编码为 %20。保持编码和换行，测试 GBK+CRLF。新建 UTF-8 无 BOM、LF。 |
| M4 | 一文档一窗口，单实例转发。停止输入 500 ms 原子保存，Ctrl+S 立即保存，脏文档每 5 秒写入 %APPDATA%\LocalMark\recovery，恢复或丢弃列表，7 天清理。文件、编辑、段落、格式、视图、主题、帮助菜单与 keymap 共用快捷键。源码、专注、打字机模式，字数和会话恢复。 |
| M5 | Github、Night、Newsprint、Pixyll、Gothic 五套 TOML 主题与手动重载。外观、编辑器、图片、导出设置。自包含 HTML，后续导出项置灰。Inno Setup 按用户安装，文件关联可选，另出便携 zip。通过七条验收再发布。 |
| v1.1 | 按顺序加入 RaTeX、Mermaid、Typst PDF 与打印、Pandoc，再做智能粘贴、复制 HTML、全局搜索、自定义快捷键和表格单元格编辑。 |
