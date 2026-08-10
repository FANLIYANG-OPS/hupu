//! 程序入口：负责渲染器选择、Windows 无显卡兼容，以及 egui 主窗口启动。
//!
//! 架构概览：
//! - Linux / 开发环境：默认使用 Glow (OpenGL) 后端
//! - Windows：优先 Wgpu (DirectX)，失败时回退 Glow；若检测到 Mesa 软件 OpenGL 则直接使用 Glow
//! - 崩溃与启动日志写入 `hupu-crawler.log`（与 exe 同目录）

mod app;
mod crawler;
mod models;
mod persistence;

/// 应用入口。Windows 与 non-Windows 走不同渲染器选择逻辑。
fn main() -> eframe::Result<()> {
    install_panic_hook();

    #[cfg(target_os = "windows")]
    {
        return run_on_windows();
    }

    #[cfg(not(target_os = "windows"))]
    {
        run_with_renderer(eframe::Renderer::Glow)
    }
}

/// Windows 专用启动路径：根据环境变量、Mesa DLL、Wgpu 可用性选择渲染器。
///
/// 优先级：
/// 1. `HUPU_RENDERER` 环境变量强制指定
/// 2. exe 同目录存在 `opengl32.dll`（Mesa）→ Glow
/// 3. 默认 Wgpu，失败回退 Glow
#[cfg(target_os = "windows")]
fn run_on_windows() -> eframe::Result<()> {
    let has_mesa = setup_mesa_software_gl();

    match std::env::var("HUPU_RENDERER")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "glow" | "opengl" | "gl" => {
            log_crash("使用 HUPU_RENDERER 指定 Glow 渲染器");
            return run_with_renderer(eframe::Renderer::Glow);
        }
        "wgpu" | "dx12" | "vulkan" => {
            log_crash("使用 HUPU_RENDERER 指定 Wgpu 渲染器");
            return run_with_renderer(eframe::Renderer::Wgpu);
        }
        _ => {}
    }

    if has_mesa {
        log_crash("检测到 Mesa 软件 OpenGL，使用 Glow (llvmpipe)");
        return match run_with_renderer(eframe::Renderer::Glow) {
            Ok(()) => Ok(()),
            Err(err) => {
                print_no_gpu_help(&err);
                Err(err)
            }
        };
    }

    match run_with_renderer(eframe::Renderer::Wgpu) {
        Ok(()) => Ok(()),
        Err(wgpu_err) => {
            log_crash(&format!("Wgpu 启动失败，回退 Glow: {wgpu_err}"));
            eprintln!("DirectX/Wgpu 不可用，正在尝试 OpenGL (Glow)…");
            match run_with_renderer(eframe::Renderer::Glow) {
                Ok(()) => Ok(()),
                Err(glow_err) => {
                    print_no_gpu_help(&glow_err);
                    Err(glow_err)
                }
            }
        }
    }
}

/// 检测 exe 同目录下的 Mesa `opengl32.dll`，并配置软件渲染环境变量。
///
/// 同时创建 `hupu-crawler.exe.local` 以让 Windows 优先加载同目录 DLL。
#[cfg(target_os = "windows")]
fn setup_mesa_software_gl() -> bool {
    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
    else {
        return false;
    };

    let mesa_opengl = dir.join("opengl32.dll");
    if !mesa_opengl.is_file() {
        return false;
    }

    let _ = std::fs::File::create(dir.join("hupu-crawler.exe.local"));
    std::env::set_var("GALLIUM_DRIVER", "llvmpipe");
    std::env::set_var("LIBGL_ALWAYS_SOFTWARE", "1");
    true
}

/// 所有渲染器均失败时在控制台打印 Mesa 安装指引。
#[cfg(target_os = "windows")]
fn print_no_gpu_help(err: &eframe::Error) {
    log_crash(&format!("所有渲染器均失败: {err}"));
    eprintln!();
    eprintln!("当前环境无可用显卡（OpenGL 1.1 / 无 Wgpu 适配器）。");
    eprintln!("请安装 Mesa 软件 OpenGL 后重试：");
    eprintln!("  1. 将 setup-mesa-windows.ps1 放到 exe 同目录");
    eprintln!("  2. PowerShell 执行: powershell -ExecutionPolicy Bypass -File setup-mesa-windows.ps1");
    eprintln!("  3. 双击 启动.bat 或 hupu-crawler.exe");
    eprintln!();
    eprintln!("详细日志: hupu-crawler.log");
}

/// 使用指定 egui 渲染器启动原生窗口，并创建 [`app::HupuCrawlerApp`] 实例。
fn run_with_renderer(renderer: eframe::Renderer) -> eframe::Result<()> {
    let renderer_name = match renderer {
        eframe::Renderer::Wgpu => "Wgpu",
        eframe::Renderer::Glow => "Glow",
    };
    log_crash(&format!("尝试使用 {renderer_name} 渲染器启动"));

    let options = eframe::NativeOptions {
        renderer,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };

    match eframe::run_native(
        "虎扑爬虫 | Hupu Crawler",
        options,
        Box::new(|cc| Ok(Box::new(app::HupuCrawlerApp::new(cc)))),
    ) {
        Ok(()) => {
            log_crash(&format!("{renderer_name} 渲染器正常退出"));
            Ok(())
        }
        Err(err) => {
            log_crash(&format!("{renderer_name} 启动失败: {err}"));
            Err(err)
        }
    }
}

/// 注册全局 panic 钩子，将 panic 信息追加写入日志文件。
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("panic: {info}");
        log_crash(&msg);
        eprintln!("{msg}");
        eprintln!("详细日志已写入 hupu-crawler.log（与 exe 同目录）");
    }));
}

/// 追加一行带时间戳的日志到 `hupu-crawler.log`。
fn log_crash(message: &str) {
    use std::io::Write;
    let line = format!(
        "[{}] {message}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
    );
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("hupu-crawler.log")
        .and_then(|mut f| f.write_all(line.as_bytes()));
}
