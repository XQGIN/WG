fn main() {
    slint_build::compile("ui/app.slint").expect("Slint 界面编译失败");

    // Windows 可执行文件图标（任务栏 / 资源管理器 / 窗口标题栏）
    #[cfg(target_os = "windows")]
    {
        let result = embed_resource::compile("assets/icon.rc", embed_resource::NONE);
        if let Err(err) = result.manifest_required() {
            println!("cargo:warning=嵌入应用图标失败: {err:?}");
        }
    }
}
