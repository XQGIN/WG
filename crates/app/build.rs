fn main() {
    // Windows 可执行文件图标（任务栏 / 资源管理器 / 窗口标题栏）。
    //
    // 注意：`winres` 内部调用 `reg.exe`，在受限沙箱中会被阻断，必须用纯 Rust 读注册表的
    // `embed-resource`。
    #[cfg(target_os = "windows")]
    {
        let result = embed_resource::compile("assets/icon.rc", embed_resource::NONE);
        if let Err(err) = result.manifest_required() {
            println!("cargo:warning=嵌入应用图标失败: {err:?}");
        }
    }
}
