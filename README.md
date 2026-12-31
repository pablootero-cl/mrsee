# MRSee — v0.3.0

[Español](#español) · [English](#english) · [中文](#中文) · [Français](#français) · [Português](#português) · [Deutsch](#deutsch)

---

## Español

**MRSee** (*Media RAM See*, **v0.3.0**) es un visor, reproductor y editor ligero de fotos, videos y audio desarrollado en **Rust** (`eframe` / `egui`), enfocado en la privacidad, la rapidez y el procesamiento en memoria RAM sin generar archivos temporales en disco.

### Enfoque y funciones principales
- **Privacidad y trabajo en RAM:** procesa imágenes, decodifica cuadros de video y analiza muestras de audio en memoria RAM sin crear archivos temporales en el sistema ni dejar rastros innecesarios.
- **Edición, visualización y gestión de fotos:** permite rotar 90°, aplicar espejo horizontal, redimensionar (con o sin mantener proporción), recortar de forma interactiva arrastrando el ratón o ajustando coordenadas/dimensiones, ajustar **Niveles de color** (`Ctrl + L`, con histograma en tiempo real, ajuste automático, previsualización y controles de negros, gamma/grises y blancos) y guardar o convertir entre formatos (`PNG`, `JPG`, `WEBP`, `BMP`, `GIF`). Al hacer **clic derecho sobre una imagen**, el menú contextual incluye: **ver imagen ajustada a pantalla** (por defecto) o **a tamaño original**, las secciones **«🧰 Herramientas básicas»** (espejo, girar 90°, redimensionar, niveles) y **«🤖 Herramientas IA»** (quitar fondo), además de **renombrar** o **eliminar** el archivo con popup de confirmación. Las herramientas básicas ya no ocupan la barra superior.
- **Quitar fondo con IA (100% CPU):** elimina el fondo de una foto con el modelo **RMBG-1.4** (cuantizado, incrustado en el ejecutable) sobre **ONNX Runtime 1.32.0** en un hilo de trabajo. Previsualización con damero o color sólido, restaurar el original y guardar con transparencia en **PNG** o **WebP**. La dylib de ONNX Runtime se busca junto al ejecutable y, si falta, MRSee la descarga e instala desde las releases oficiales; el modelo puede actualizarse a la última revisión desde Hugging Face. Accesible en el menú contextual de la foto («🤖 Herramientas IA») o con `Ctrl + B`.
- **Abrir con / asociación de archivos:** «Abrir con MRSee» (Linux) o abrir un archivo con la aplicación pasa la ruta al ejecutable (argv, con soporte de URI `file://` y espacios `%20`) y la foto se abre directamente, seleccionada en su carpeta.
- **Barra inferior de estado y notificaciones:** muestra en la parte inferior de la ventana el contador y nombre completo del archivo actual junto con las notificaciones de estado, manteniendo la barra superior despejada para nombres de archivo largos.
- **Gestión de metadatos:** visualiza metadatos básicos de la imagen, permite agregar o editar campos y ofrece limpieza rápida de metadatos.
- **Reproducción de video y audio embebida:** decodifica video y reproduce audio sincronizado mediante `ffmpeg` / `ffprobe` y `ffplay` / `vlc`, con controles de reproducción/pausa, bucle, volumen (`0%` a `150%`), velocidad de video (`0.5x` a `2.0x`), línea de tiempo interactiva y pantalla completa (`F11`, `Esc` o `Espacio`). En archivos de audio incluye visualizador con modos **Espectro**, **Velas** (*Candlestick Rhythm*) y **Ambos**.
- **Detección e instalación de dependencias:** detecta componentes multimedia faltantes (`ffmpeg`, `ffprobe` y reproductor de audio) y la dylib de **ONNX Runtime**, y ofrece descargar e instalar lo que falte cuando es necesario.
- **Actualizaciones integradas desde GitHub Releases (`v0.3.0`):** permite activar o desactivar la opción de *estar pendiente de nuevas actualizaciones*, comprobar versiones en `pablootero-cl/mrsee`, descargar e instalar el paquete `.zip` de tu plataforma y reiniciar la aplicación con un clic (o abrir la carpeta / página de Releases si se requiere intervención manual).
- **Interfaz adaptable, integración de escritorio y persistencia:** incluye selector de idioma (Español, English, 中文, Français, Português, Deutsch), temas **Oscuro** y **Claro**, ventana **Acerca de**, creación automática de accesos directos/integración de escritorio y guardado de configuración.
- **Estado de pruebas y compatibilidad:** **MRSee** ha sido **probado y testeado en Linux Mint Cinnamon y en Windows 11**. Desafortunadamente, **no ha podido ser probado en macOS**, aunque **teóricamente debería funcionar** gracias a su diseño multiplataforma.

### Capturas de pantalla
![Captura en Español](screenshots/1_es.png)

### Detalles técnicos
- **Arquitectura y concurrencia:** interfaz gráfica con `eframe`/`egui` y decodificación multimedia en hilos de trabajo (`std::thread`) coordinados mediante canales atómicos (`AtomicBool`), estados compartidos sincronizados y actualización de texturas en RAM.
- **IA local (Quitar fondo):** el modelo RMBG-1.4 cuantizado va incrustado en el ejecutable (`include_bytes!`, ~44 MB); la dylib de ONNX Runtime (v1.32.0) se detecta junto al ejecutable, en `mrsee-data/` o se descarga e instala bajo demanda desde las releases oficiales de Microsoft/onnxruntime. La inferencia corre en un hilo de CPU con guarda de vida atómica: si el hilo muere, la UI libera el estado y permite reintentar.
- **Motores multimedia y actualizaciones:** usa la crate `image` para manipulación de imágenes y tablas LUT de niveles en memoria, `rfd` para diálogos nativos de carpeta y guardado, `ureq` + `zip` + `tar` para consultar y extraer paquetes de GitHub Releases; en video consulta duración y dimensiones con `ffprobe` y transmite cuadros RGBA vía tuberías (`rawvideo`) desde `ffmpeg`.
- **Persistencia por sistema operativo:** guarda `theme`, `language` y `check_updates` en formato JSON (`config.json`): junto al ejecutable (`MRSee.exe`) en **Windows**, en `~/.config/mrsee/` o `$XDG_CONFIG_HOME/mrsee/` en **Linux**, y en `~/Library/Application Support/MRSee/` en **macOS** (teórico).
- **Integración de escritorio e íconos:** incrusta el ícono en el ejecutable de Windows mediante recursos y configura accesos directos, lanzadores `.desktop` (con `%f` para abrir archivos) según el sistema operativo.
- **Fuentes CJK:** detecta y carga fuentes compatibles con caracteres CJK del sistema cuando están disponibles para renderizar chino sin caracteres faltantes.

### Requisitos
- **Sistemas operativos:** probado y testeado en **Linux Mint Cinnamon** y **Windows 11**; compatible con **macOS** de forma teórica (sin pruebas en hardware/entorno Mac).
- **Dependencias en tiempo de ejecución (video y audio):** `ffmpeg` y `ffprobe` (y `ffplay` o `vlc` / `cvlc` para audio). Las funciones de visor y editor de imágenes funcionan de forma nativa.
- **Dependencia de IA (Quitar fondo):** librería dinámica de **ONNX Runtime 1.32.0** — MRSee la busca junto al ejecutable y, si falta, ofrece descargarla e instalarla desde GitHub. El modelo RMBG-1.4 va incrustado (sin descarga inicial).
- **Para compilar desde el código fuente:** toolchain de Rust (`cargo` y `rustc`) y dependencias gráficas requeridas por `eframe`/`egui` en tu sistema. En **macOS**, se requiere compilar directamente en un equipo macOS con Xcode Command Line Tools (`xcode-select --install`); no se ofrece compilación cruzada para macOS desde Linux.

### Descarga, compilación y uso
- **Descarga (Releases):** [Descargar v0.3.0 desde GitHub Releases](https://github.com/pablootero-cl/mrsee/releases)
- **Compilación y ejecución desde el código fuente (Linux / macOS):**

```bash
cargo build --release
./target/release/mrsee
```

- **Compilación en macOS (nativa en el equipo del usuario, sin pruebas reales en Mac):**

```bash
xcode-select --install
cargo build --release
./target/release/mrsee
```

---

## English

**MRSee** (*Media RAM See*, **v0.3.0**) is a lightweight photo, video, and audio viewer, player, and editor built in **Rust** (`eframe` / `egui`), focused on privacy, speed, and RAM-based processing without creating temporary files on disk.

### Focus and Core Features
- **Privacy & RAM Processing:** processes images, decodes video frames, and analyzes audio samples in RAM without creating temporary files on disk or leaving extra traces.
- **Photo Editing, Viewing & File Actions:** supports 90° rotation, horizontal flip, resizing (with or without aspect ratio lock), interactive mouse-drag cropping (plus numeric coordinates/dimensions), **Color Levels** adjustment (`Ctrl + L`, featuring a live luminance histogram, auto-levels, real-time preview, and black/gamma/white controls), and saving or converting across formats (`PNG`, `JPG`, `WEBP`, `BMP`, `GIF`). **Right-clicking on an image** opens a context menu with: **fit to screen** (default) or **original size**, the **«🧰 Basic tools»** section (flip, rotate 90°, resize, levels) and the **«🤖 AI tools»** section (remove background), plus **rename** or **delete** with a confirmation popup. The basic tools no longer occupy the top toolbar.
- **AI Background Removal (100% CPU):** removes the background of a photo using the **RMBG-1.4** model (quantized, embedded in the executable) on **ONNX Runtime 1.32.0** in a worker thread. Checkerboard or solid-color preview, restore the original, and save with transparency as **PNG** or **WebP**. The ONNX Runtime dylib is looked up next to the executable and, if missing, MRSee downloads and installs it from the official releases; the model can be updated to the latest revision from Hugging Face. Accessible from the photo context menu («🤖 AI tools») or `Ctrl + B`.
- **Open with / file association:** «Open with MRSee» (Linux) or opening a file with the app passes the path to the executable (argv, with `file://` URI and `%20` space support) and the photo opens directly, selected in its folder.
- **Bottom Status Bar:** displays the current file index/count, full file name, and status notifications in a dedicated bottom bar so long file names never overlap top toolbar buttons.
- **Metadata Management:** displays image metadata fields, allows adding or editing entries, and provides quick metadata clearing.
- **Embedded Video & Audio Playback:** decodes video and plays synchronized audio via `ffmpeg` / `ffprobe` and `ffplay` / `vlc`, including play/pause, loop, volume (`0%` to `150%`), playback speed (`0.5x` to `2.0x`), interactive timeline seeking, and fullscreen mode (`F11`, `Esc`, or `Space`). Audio playback includes a visualizer with **Spectrum**, **Candles** (*Candlestick Rhythm*), and **Both** modes.
- **Dependency Detection & Setup:** checks for missing multimedia tools (`ffmpeg`, `ffprobe`, and an audio player) and the **ONNX Runtime** dylib, and helps download and install whatever is missing.
- **Built-in GitHub Releases Updater (`v0.3.0`):** lets you watch for new updates automatically, check `pablootero-cl/mrsee`, download and apply the matching `.zip` archive for your platform, and restart the app with one click (or open the folder / Releases page if manual handling is needed).
- **Customizable UI, Desktop Integration & Persistence:** includes a language selector (Spanish, English, Chinese, French, Portuguese, German), **Dark** and **Light** themes, an **About** dialog, automatic desktop/menu integration, and settings persistence.
- **Testing Status & Platform Compatibility:** **MRSee** has been **tested and verified on Linux Mint Cinnamon and Windows 11**. Unfortunately, **it has not been tested on macOS**, though **it should theoretically work** given its cross-platform structure.

### Screenshots
![English Screenshot](screenshots/1_in.png)

### Technical Details
- **Architecture & Concurrency:** built with `eframe`/`egui`, running media decoding on background threads (`std::thread`) coordinated with atomic cancellation flags (`AtomicBool`), synchronized shared state, and in-memory texture uploads.
- **Local AI (Remove Background):** the quantized RMBG-1.4 model is embedded in the executable (`include_bytes!`, ~44 MB); the ONNX Runtime dylib (v1.32.0) is detected next to the executable, under `mrsee-data/`, or downloaded and installed on demand from the official Microsoft/onnxruntime releases. Inference runs on a CPU thread with an atomic liveness guard: if the thread dies, the UI frees the state and allows retrying.
- **Media Engines & Updater:** uses the `image` crate for in-memory photo operations and LUT-based levels adjustments, `rfd` for native folder and save dialogs, and `ureq` + `zip` + `tar` to check and extract release packages from GitHub; for video, probes duration and dimensions with `ffprobe` and streams RGBA frames over pipes (`rawvideo`) from `ffmpeg`.
- **OS-Aware Persistence:** stores `theme`, `language`, and `check_updates` as JSON (`config.json`): alongside the executable (`MRSee.exe`) on **Windows**, under `~/.config/mrsee/` or `$XDG_CONFIG_HOME/mrsee/` on **Linux**, and under `~/Library/Application Support/MRSee/` on **macOS** (theoretical).
- **Desktop Integration & Icons:** embeds the application icon into Windows executable resources and sets up desktop shortcuts and `.desktop` launchers (with `%f` for opening files) per operating system.
- **CJK Font Fallback:** locates and loads available CJK system fonts so Chinese characters render cleanly instead of missing glyphs.

### Requirements
- **Operating Systems:** tested and verified on **Linux Mint Cinnamon** and **Windows 11**; **macOS** is supported theoretically (untested on macOS).
- **Runtime Dependencies (Video & Audio):** `ffmpeg` and `ffprobe` (plus `ffplay` or `vlc` / `cvlc` for audio). Photo viewing and editing work natively.
- **AI Dependency (Remove Background):** the **ONNX Runtime 1.32.0** dynamic library — MRSee looks for it next to the executable and, if missing, offers to download and install it from GitHub. The RMBG-1.4 model is embedded (no initial download).
- **Build Dependencies:** Rust toolchain (`cargo` and `rustc`) and system GUI libraries required by `eframe`/`egui`. On **macOS**, building must be performed natively on a macOS machine with Xcode Command Line Tools (`xcode-select --install`); cross-compiling for macOS from Linux is not supported/provided.

### Download, Build and Run
- **Download (Releases):** [Download v0.3.0 from GitHub Releases](https://github.com/pablootero-cl/mrsee/releases)
- **Build and run from source (Linux / macOS):**

```bash
cargo build --release
./target/release/mrsee
```

- **Build on macOS (natively on the user's machine, theoretically supported / untested):**

```bash
xcode-select --install
cargo build --release
./target/release/mrsee
```

---

## 中文

**MRSee**（*Media RAM See*，**v0.3.0**）是一款使用 **Rust**（`eframe` / `egui`）开发的轻量级图片、视频与音频查看、播放及编辑工具，注重隐私保护、响应速度与纯内存处理，不在磁盘生成临时文件。

### 核心定位与功能
- **隐私与内存处理：** 在内存（RAM）中处理图像、解码视频帧并分析音频采样，不产生磁盘临时文件。
- **图片编辑、查看与文件操作：** 支持 90° 旋转、水平镜像、调整尺寸（可保持或自由调整宽高比）、鼠标拖拽裁剪（支持精确数值调整）、**色阶调整**（`Ctrl + L`，内置亮度直方图、自动色阶、实时预览以及黑场、灰场/伽马、白场滑块）以及多格式保存与转换（`PNG`、`JPG`、`WEBP`、`BMP`、`GIF`）。在图片上**右键点击**可打开上下文菜单：**适应屏幕**（默认）或**原始尺寸**、「**🧰 基本工具**」区（镜像、旋转 90°、调整尺寸、色阶）与「**🤖 AI 工具**」区（去除背景），以及**重命名**或带确认弹窗的**删除**。基本工具不再占用顶部工具栏。
- **AI 去除背景（100% CPU）：** 使用**RMBG-1.4**模型（量化版，内嵌于可执行文件）在 **ONNX Runtime 1.32.0** 的工作线程上去除照片背景。棋盘格或纯色预览、恢复原图、以 **PNG** 或 **WebP** 保存透明结果。ONNX Runtime 动态库在可执行文件旁查找，缺失时 MRSee 会从官方 Releases 下载并安装；模型可更新至 Hugging Face 的最新版本。可从图片上下文菜单（「🤖 AI 工具」）或 `Ctrl + B` 访问。
- **打开方式 / 文件关联：**「用 MRSee 打开」（Linux）或直接用应用打开文件时，路径会传给可执行文件（argv，支持 `file://` URI 与 `%20` 空格），照片直接打开并在其文件夹中选中。
- **底部状态栏：** 在窗口底部显示当前文件序号/总数、完整文件名及状态提示，避免长文件名遮挡顶部工具栏按钮。
- **元数据管理：** 查看图片元数据字段，支持添加/编辑字段及一键清除元数据。
- **内置视频与音频播放：** 通过 `ffmpeg` / `ffprobe` 与 `ffplay` / `vlc` 解码画面并同步播放音频，支持播放/暂停、循环播放、音量调节（`0%` 至 `150%`）、倍速控制（`0.5x` 至 `2.0x`）、时间轴跳转与全屏模式（`F11`、`Esc` 或 `空格`）。音频播放支持**频谱**、**K线律动**（*Candlestick Rhythm*）和**两者**可视化模式。
- **依赖检测与安装：** 检测缺失的多媒体组件（`ffmpeg`、`ffprobe` 及音频播放器）与 **ONNX Runtime** 动态库，并在需要时提供下载安装引导。
- **内置 GitHub Releases 更新器（`v0.3.0`）：** 支持自动关注新版本更新、立即检查 `pablootero-cl/mrsee`、下载并应用对应平台的 `.zip` 压缩包后一键重启（或在需要手动处理时打开文件夹或 Releases 页面）。
- **界面定制、桌面集成与配置保存：** 支持多语言切换（西班牙语、英语、中文、法语、葡萄牙语、德语）、**深色**与**浅色**主题、**关于**窗口、桌面/菜单快捷方式集成以及配置持久化。
- **测试状态与兼容性：** **MRSee** 已在 **Linux Mint Cinnamon** 和 **Windows 11** 上经过**实际测试与验证**。很遗憾，目前**尚未在 macOS 上进行实际测试**，但凭借跨平台架构，**理论上应当可以正常运行**。

### 界面截图
![中文界面截图](screenshots/1_ch.png)

### 技术细节
- **架构与并发：** 基于 `eframe`/`egui` 构建，媒体解码运行在后台线程（`std::thread`），通过原子取消标志（`AtomicBool`）、同步共享状态与内存纹理更新协同工作。
- **本地 AI（去除背景）：** 量化版 RMBG-1.4 模型内嵌于可执行文件（`include_bytes!`，约 44 MB）；ONNX Runtime 动态库（v1.32.0）在可执行文件旁、`mrsee-data/` 中检测，或按需从 Microsoft/onnxruntime 官方 Releases 下载安装。推理在 CPU 线程上运行，带原子生命守卫：线程死亡时 UI 释放状态并允许重试。
- **多媒体引擎与更新器：** 使用 `image` 库在内存中编辑图像与处理 LUT 色阶映射，使用 `rfd` 调用系统文件夹与保存对话框，使用 `ureq` + `zip` + `tar` 从 GitHub Releases 检查并解压更新包；视频部分通过 `ffprobe` 获取时长与分辨率，并通过管道（`rawvideo`）读取 `ffmpeg` 输出的 RGBA 帧。
- **按系统保存配置：** 将 `theme`、`language` 和 `check_updates` 以 JSON（`config.json`）保存：**Windows** 下保存在可执行文件（`MRSee.exe`）同级目录，**Linux** 下保存在 `~/.config/mrsee/` 或 `$XDG_CONFIG_HOME/mrsee/`，**macOS**（理论支持）下保存在 `~/Library/Application Support/MRSee/`。
- **桌面集成与图标：** 在 Windows 可执行文件中嵌入图标资源，并根据不同操作系统生成快捷方式、`.desktop` 启动项（含 `%f` 以打开文件）。
- **CJK 字体支持：** 自动查找并加载系统中可用的 CJK 字体，确保中文字符正常显示。

### 系统要求
- **操作系统：** 已在 **Linux Mint Cinnamon** 和 **Windows 11** 上测试通过；支持 **macOS**（理论支持，未在 Mac 设备上实测）。
- **运行依赖（视频与音频）：** `ffmpeg` 与 `ffprobe`（音频需 `ffplay` 或 `vlc` / `cvlc`）。图片浏览与编辑无需外部视频工具。
- **AI 依赖（去除背景）：** **ONNX Runtime 1.32.0** 动态库 —— MRSee 在可执行文件旁查找，缺失时提供从 GitHub 下载安装。RMBG-1.4 模型已内嵌（无需初始下载）。
- **编译依赖：** Rust 工具链（`cargo`、`rustc`）及 `eframe`/`egui` 所需的系统图形库。在 **macOS** 上，需在 macOS 设备上原生编译并安装 Xcode Command Line Tools（`xcode-select --install`）；不支持在 Linux 上交叉编译 macOS 版本。

### 下载、编译与运行
- **下载（Releases）：** [从 GitHub Releases 下载 v0.3.0](https://github.com/pablootero-cl/mrsee/releases)
- **从源码编译并运行（Linux / macOS）：**

```bash
cargo build --release
./target/release/mrsee
```

- **在 macOS 上原生编译（理论支持，未实测）：**

```bash
xcode-select --install
cargo build --release
./target/release/mrsee
```

---

## Français

**MRSee** (*Media RAM See*, **v0.3.0**) est une visionneuse, un lecteur et un éditeur léger de photos, vidéos et audio développé en **Rust** (`eframe` / `egui`), axé sur la confidentialité, la rapidité et le traitement en mémoire RAM sans générer de fichiers temporaires sur le disque.

### Objectif et fonctionnalités clés
- **Confidentialité et traitement en RAM :** traite les images, décode les trames vidéo et analyse les échantillons audio en mémoire RAM sans créer de fichiers temporaires sur le disque.
- **Édition photo, affichage et gestion des fichiers :** prend en charge la rotation à 90°, le miroir horizontal, le redimensionnement (avec ou sans conservation des proportions), le rognage interactif à la souris (avec ajustement numérique), le réglage des **Niveaux de couleur** (`Ctrl + L`, avec histogramme en direct, niveaux automatiques, aperçu temps réel et réglages noirs/gamma/blancs) ainsi que l'enregistrement ou la conversion entre formats (`PNG`, `JPG`, `WEBP`, `BMP`, `GIF`). Un **clic droit sur une image** ouvre un menu contextuel avec : **ajustée à l'écran** (par défaut) ou **taille d'origine**, la section **«🧰 Outils de base»** (miroir, rotation 90°, redimensionnement, niveaux) et la section **«🤖 Outils IA»** (supprimer l'arrière-plan), plus **renommer** ou **supprimer** le fichier après confirmation. Les outils de base n'encombrent plus la barre d'outils.
- **Suppression d'arrière-plan par IA (100% CPU) :** supprime l'arrière-plan d'une photo avec le modèle **RMBG-1.4** (quantifié, intégré à l'exécutable) sur **ONNX Runtime 1.32.0** dans un fil de travail. Aperçu damier ou couleur unie, restauration de l'original et enregistrement avec transparence en **PNG** ou **WebP**. La dylib ONNX Runtime est cherchée à côté de l'exécutable et, si elle manque, MRSee la télécharge et l'installe depuis les releases officielles ; le modèle peut être mis à jour depuis Hugging Face. Accessible depuis le menu contextuel de la photo («🤖 Outils IA») ou `Ctrl + B`.
- **Ouvrir avec / association de fichiers :** «Ouvrir avec MRSee» (Linux) ou ouvrir un fichier avec l'application transmet le chemin à l'exécutable (argv, avec prise en charge des URI `file://` et des espaces `%20`) et la photo s'ouvre directement, sélectionnée dans son dossier.
- **Barre d'état inférieure :** affiche au bas de la fenêtre le compteur, le nom complet du fichier actif et les notifications d'état afin que les noms de fichiers longs ne chevauchent pas la barre supérieure.
- **Gestion des métadonnées :** affiche les métadonnées de l'image, permet d'ajouter ou modifier des champs et propose l'effacement rapide des métadonnées.
- **Lecture vidéo et audio intégrée :** décode la vidéo et lit l'audio synchronisé via `ffmpeg` / `ffprobe` et `ffplay` / `vlc`, avec lecture/pause, boucle, volume (`0 %` à `150 %`), vitesse vidéo (`0.5x` à `2.0x`), navigation sur la timeline et plein écran (`F11`, `Échap` ou `Espace`). La lecture audio inclut des modes **Spectre**, **Bougies** (*Candlestick Rhythm*) et **Les deux**.
- **Détection et installation des dépendances :** détecte les outils multimédias manquants (`ffmpeg`, `ffprobe` et lecteur audio) ainsi que la dylib **ONNX Runtime** et aide à télécharger et installer ce qui manque.
- **Mise à jour intégrée via GitHub Releases (`v0.3.0`) :** permet de surveiller les nouvelles mises à jour, vérifier `pablootero-cl/mrsee`, télécharger et appliquer l'archive `.zip` adaptée à votre système puis redémarrer en un clic (ou ouvrir le dossier / la page Releases si besoin).
- **Interface personnalisable, intégration bureau et persistance :** inclut un sélecteur de langue (espagnol, anglais, chinois, français, portugais, allemand), les thèmes **Sombre** et **Clair**, une fenêtre **À propos**, l'intégration bureau/menu et l'enregistrement des préférences.
- **État des tests et compatibilité :** **MRSee** a été **testé et éprouvé sous Linux Mint Cinnamon et sous Windows 11**. Malheureusement, **il n'a pas pu être testé sur macOS**, mais **il devrait théoriquement fonctionner** grâce à sa conception multiplateforme.

### Captures d'écran
![Capture en français](screenshots/1_fr.png)

### Détails techniques
- **Architecture et concurrence :** interface `eframe`/`egui` avec décodage multimédia sur des threads dédiés (`std::thread`) coordonnés par un indicateur d'annulation atomique (`AtomicBool`), un état partagé synchronisé et la mise à jour des textures en mémoire.
- **IA locale (suppression d'arrière-plan) :** le modèle RMBG-1.4 quantifié est intégré à l'exécutable (`include_bytes!`, ~44 Mo) ; la dylib ONNX Runtime (v1.32.0) est détectée à côté de l'exécutable, dans `mrsee-data/`, ou téléchargée et installée à la demande depuis les releases officielles de Microsoft/onnxruntime. L'inférence s'exécute dans un fil CPU avec un garde de vie atomique : si le fil meurt, l'interface libère l'état et permet de réessayer.
- **Moteurs multimédias et mises à jour :** utilise la crate `image` pour les opérations photo et les tables LUT de niveaux en RAM, `rfd` pour les boîtes de dialogue et `ureq` + `zip` + `tar` pour vérifier et extraire les paquets depuis GitHub Releases ; pour la vidéo, interroge la durée et les dimensions via `ffprobe` et lit les trames RGBA via des tubes (`rawvideo`) depuis `ffmpeg`.
- **Persistance selon l'OS :** enregistre `theme`, `language` et `check_updates` au format JSON (`config.json`) : à côté de l'exécutable (`MRSee.exe`) sous **Windows**, dans `~/.config/mrsee/` ou `$XDG_CONFIG_HOME/mrsee/` sous **Linux**, et dans `~/Library/Application Support/MRSee/` sous **macOS** (théorique).
- **Intégration bureau et icônes :** intègre l'icône dans les ressources de l'exécutable Windows et crée les raccourcis ou entrées d'application (lanceurs `.desktop` avec `%f` pour ouvrir des fichiers) selon le système d'exploitation.
- **Polices CJK :** détecte et charge les polices CJK disponibles sur le système afin d'afficher correctement les caractères chinois.

### Prérequis
- **Systèmes d'exploitation :** testé et vérifié sous **Linux Mint Cinnamon** et sous **Windows 11** ; pris en charge théoriquement sous **macOS** (non testé sur Mac).
- **Dépendances d'exécution (vidéo et audio) :** `ffmpeg` et `ffprobe` (ainsi que `ffplay` ou `vlc` / `cvlc` pour l'audio). L'affichage et l'édition d'images fonctionnent nativement.
- **Dépendance IA (suppression d'arrière-plan) :** la bibliothèque dynamique **ONNX Runtime 1.32.0** — MRSee la cherche à côté de l'exécutable et propose de la télécharger et l'installer depuis GitHub si elle manque. Le modèle RMBG-1.4 est intégré (aucun téléchargement initial).
- **Dépendances de compilation :** chaîne d'outils Rust (`cargo` et `rustc`) et bibliothèques système nécessaires à `eframe`/`egui`. Sous **macOS**, la compilation doit se faire nativement sur une machine macOS avec les Xcode Command Line Tools (`xcode-select --install`) ; la compilation croisée pour macOS depuis Linux n'est pas prise en charge.

### Téléchargement, compilation et exécution
- **Téléchargement (Releases) :** [Télécharger la v0.3.0 sur GitHub Releases](https://github.com/pablootero-cl/mrsee/releases)
- **Compilation et exécution depuis les sources (Linux / macOS) :**

```bash
cargo build --release
./target/release/mrsee
```

- **Compilation native sous macOS (support théorique, non testé) :**

```bash
xcode-select --install
cargo build --release
./target/release/mrsee
```

---

## Português

**MRSee** (*Media RAM See*, **v0.3.0**) é um visualizador, reprodutor e editor leve de fotos, vídeos e áudio desenvolvido em **Rust** (`eframe` / `egui`), focado em privacidade, velocidade e processamento na memória RAM sem gerar arquivos temporários em disco.

### Foco e recursos principais
- **Privacidade e processamento em RAM:** processa imagens, decodifica quadros de vídeo e analisa amostras de áudio na memória RAM sem criar arquivos temporários em disco.
- **Edição de fotos, visualização e ações de arquivo:** permite girar 90°, espelhar na horizontal, redimensionar (mantendo ou não a proporção), recortar de forma interativa com o mouse (com ajuste numérico), ajustar **Níveis de cor** (`Ctrl + L`, com histograma em tempo real, ajuste automático, pré-visualização e controles de pretos, gama/cinzas e brancos) e salvar ou converter entre formatos (`PNG`, `JPG`, `WEBP`, `BMP`, `GIF`). Ao **clicar com o botão direito sobre uma imagem**, abre-se um menu contextual com: **ajustada à tela** (padrão) ou **tamanho original**, a seção **«🧰 Ferramentas básicas»** (espelho, girar 90°, redimensionar, níveis) e a seção **«🤖 Ferramentas IA»** (remover fundo), além de **renomear** ou **excluir** o arquivo após confirmação. As ferramentas básicas não ocupam mais a barra superior.
- **Remoção de fundo com IA (100% CPU):** remove o fundo de uma foto com o modelo **RMBG-1.4** (quantizado, embutido no executável) sobre o **ONNX Runtime 1.32.0** em uma thread de trabalho. Pré-visualização xadrez ou cor sólida, restaurar o original e salvar com transparência em **PNG** ou **WebP**. A dylib do ONNX Runtime é procurada junto ao executável e, se faltar, o MRSee a baixa e instala a partir das releases oficiais; o modelo pode ser atualizado para a revisão mais recente do Hugging Face. Acessível no menu contextual da foto («🤖 Ferramentas IA») ou com `Ctrl + B`.
- **Abrir com / associação de arquivos:** «Abrir com MRSee» (Linux) ou abrir um arquivo com a aplicação passa o caminho ao executável (argv, com suporte a URI `file://` e espaços `%20`) e a foto abre diretamente, selecionada em sua pasta.
- **Barra inferior de status:** exibe na parte inferior da janela o contador e o nome completo do arquivo atual junto às notificações de status, evitando que nomes longos sobreponham os botões da barra superior.
- **Gerenciamento de metadados:** exibe campos de metadados da imagem, permite adicionar ou editar campos e oferece limpeza rápida de metadados.
- **Reprodução de vídeo e áudio embutida:** decodifica vídeo e reproduz áudio sincronizado com `ffmpeg` / `ffprobe` e `ffplay` / `vlc`, incluindo reproduzir/pausar, loop, volume (`0%` a `150%`), velocidade (`0.5x` a `2.0x`), linha do tempo e tela cheia (`F11`, `Esc` ou `Espaço`). No áudio inclui modos **Espectro**, **Velas** (*Candlestick Rhythm*) e **Ambos**.
- **Detecção e instalação de dependências:** identifica componentes multimídia ausentes (`ffmpeg`, `ffprobe` e player de áudio) e a dylib do **ONNX Runtime**, e auxilia a baixar e instalar o que faltar.
- **Atualizador integrado pelo GitHub Releases (`v0.3.0`):** permite ficar atento a novas atualizações, verificar `pablootero-cl/mrsee`, baixar e aplicar o pacote `.zip` da sua plataforma e reiniciar com um clique (ou abrir a pasta / página de Releases se precisar de ação manual).
- **Interface adaptável, integração com o sistema e persistência:** inclui seletor de idioma (espanhol, inglês, chinês, francês, português, alemão), temas **Escuro** e **Claro**, janela **Sobre**, integração de atalhos/menu e salvamento das configurações.
- **Estado de testes e compatibilidade:** o **MRSee** foi **testado e verificado no Linux Mint Cinnamon e no Windows 11**. Infelizmente, **não pôde ser testado no macOS**, mas **teoricamente deve funcionar** devido à sua arquitetura multiplataforma.

### Capturas de tela
![Captura em português](screenshots/1_pr.png)

### Detalhes técnicos
- **Arquitetura e concorrência:** interface em `eframe`/`egui` com decodificação multimídia em *threads* (`std::thread`) coordenadas por sinalizador atômico de cancelamento (`AtomicBool`), estado compartilhado sincronizado e atualização de texturas em memória.
- **IA local (remoção de fundo):** o modelo RMBG-1.4 quantizado vai embutido no executável (`include_bytes!`, ~44 MB); a dylib do ONNX Runtime (v1.32.0) é detectada junto ao executável, em `mrsee-data/`, ou baixada e instalada sob demanda a partir das releases oficiais da Microsoft/onnxruntime. A inferência roda em uma thread de CPU com guarda de vida atômica: se a thread morrer, a UI libera o estado e permite tentar de novo.
- **Motores multimídia e atualizações:** usa a *crate* `image` para operações de foto e tabelas LUT de níveis em memória, `rfd` para diálogos de pasta e salvamento e `ureq` + `zip` + `tar` para verificar e extrair pacotes do GitHub Releases; no vídeo, consulta duração e dimensões com `ffprobe` e lê quadros RGBA por *pipes* (`rawvideo`) a partir do `ffmpeg`.
- **Persistência por sistema operacional:** salva `theme`, `language` e `check_updates` em JSON (`config.json`): ao lado do executável (`MRSee.exe`) no **Windows**, em `~/.config/mrsee/` ou `$XDG_CONFIG_HOME/mrsee/` no **Linux**, e em `~/Library/Application Support/MRSee/` no **macOS** (teórico).
- **Integração de área de trabalho e ícones:** embute o ícone nos recursos do executável do Windows e cria atalhos, lançadores `.desktop` (com `%f` para abrir arquivos) conforme o sistema operacional.
- **Fontes CJK:** localiza e carrega fontes CJK disponíveis no sistema para garantir a renderização correta de caracteres chineses.

### Requisitos
- **Sistemas operacionais:** testado e verificado no **Linux Mint Cinnamon** e no **Windows 11**; compatível teoricamente com **macOS** (sem testes em ambiente Mac).
- **Dependências de execução (vídeo e áudio):** `ffmpeg` e `ffprobe` (além de `ffplay` ou `vlc` / `cvlc` para áudio). Visualização e edição de imagens funcionam nativamente.
- **Dependência de IA (remoção de fundo):** a biblioteca dinâmica do **ONNX Runtime 1.32.0** — o MRSee a procura junto ao executável e, se faltar, oferece baixá-la e instalá-la do GitHub. O modelo RMBG-1.4 vai embutido (sem download inicial).
- **Dependências de compilação:** *toolchain* Rust (`cargo` e `rustc`) e bibliotecas gráficas do sistema exigidas por `eframe`/`egui`. No **macOS**, a compilação deve ser feita nativamente em uma máquina macOS com o Xcode Command Line Tools (`xcode-select --install`); não há suporte a compilação cruzada para macOS a partir do Linux.

### Download, compilação e execução
- **Download (Releases):** [Baixar v0.3.0 no GitHub Releases](https://github.com/pablootero-cl/mrsee/releases)
- **Compilação e execução a partir do código-fonte (Linux / macOS):**

```bash
cargo build --release
./target/release/mrsee
```

- **Compilação nativa no macOS (suporte teórico, não testado):**

```bash
xcode-select --install
cargo build --release
./target/release/mrsee
```

---

## Deutsch

**MRSee** (*Media RAM See*, **v0.3.0**) ist ein schlanker Foto-, Video- und Audio-Viewer, -Player sowie -Editor in **Rust** (`eframe` / `egui`) mit Fokus auf Datenschutz, Geschwindigkeit und Verarbeitung im Arbeitsspeicher (RAM) ohne temporäre Dateien auf dem Datenträger.

### Fokus und Hauptfunktionen
- **Datenschutz & RAM-Verarbeitung:** verarbeitet Bilder, dekodiert Videobilder und analysiert Audiosamples im Arbeitsspeicher, ohne temporäre Dateien auf der Festplatte anzulegen.
- **Fotobearbeitung, Ansicht & Dateiaktionen:** unterstützt 90°-Drehung, horizontales Spiegeln, Skalieren (mit oder ohne Seitenverhältnis), interaktives Zuschneiden mit der Maus (sowie numerischer Anpassung), **Tonwertkorrektur / Farbpegel** (`Ctrl + L`, mit Live-Histogramm, Auto-Tonwert, Echtzeitvorschau sowie Schwarz-, Gamma- und Weißpunktreglern) und Speichern bzw. Konvertieren zwischen Formaten (`PNG`, `JPG`, `WEBP`, `BMP`, `GIF`). Ein **Rechtsklick auf ein Bild** öffnet ein Kontextmenü mit: **an Bildschirm anpassen** (Standard) oder **Originalgröße**, dem Abschnitt **«🧰 Basiswerkzeuge»** (Spiegeln, 90° drehen, skalieren, Tonwertkorrektur) und dem Abschnitt **«🤖 KI-Werkzeuge»** (Hintergrund entfernen) sowie **Umbenennen** oder **Löschen** nach Bestätigung. Die Basiswerkzeuge belegen nicht mehr die obere Leiste.
- **Hintergrund mit KI entfernen (100% CPU):** entfernt den Hintergrund eines Fotos mit dem Modell **RMBG-1.4** (quantisiert, im Executable eingebettet) auf **ONNX Runtime 1.32.0** in einem Arbeits-Thread. Schachbrett- oder einfarbige Vorschau, Wiederherstellung des Originals und Speichern mit Transparenz als **PNG** oder **WebP**. Die ONNX-Runtime-Dylib wird neben dem Executable gesucht; fehlt sie, lädt und installiert MRSee sie aus den offiziellen Releases. Das Modell kann auf die neueste Revision von Hugging Face aktualisiert werden. Zugreifbar über das Kontextmenü des Fotos («🤖 KI-Werkzeuge») oder `Ctrl + B`.
- **Öffnen mit / Dateiverknüpfung:** «Mit MRSee öffnen» (Linux) oder das Öffnen einer Datei mit der App übergibt den Pfad an den Executable (argv, mit `file://`-URI- und `%20`-Leerzeichen-Unterstützung); das Foto öffnet sich direkt, ausgewählt in seinem Ordner.
- **Untere Statusleiste:** zeigt am unteren Fensterrand die aktuelle Dateinummer, den vollständigen Dateinamen sowie Statusmeldungen an, damit lange Dateinamen nicht mit den Schaltflächen der oberen Leiste überlappen.
- **Metadatenverwaltung:** zeigt Bild-Metadaten an, erlaubt das Hinzufügen oder Bearbeiten von Feldern und bietet schnelles Entfernen von Metadaten.
- **Integrierte Video- & Audiowiedergabe:** dekodiert Videos und spielt synchronisierten Ton über `ffmpeg` / `ffprobe` sowie `ffplay` / `vlc` ab, inklusive Play/Pause, Schleife, Lautstärke (`0 %` bis `150 %`), Geschwindigkeit (`0.5x` bis `2.0x`), Zeitleiste und Vollbild (`F11`, `Esc` oder `Leertaste`). Für Audio stehen die Visualisierungsmodi **Spektrum**, **Kerzen** (*Candlestick Rhythm*) und **Beides** zur Verfügung.
- **Abhängigkeitserkennung & -Installation:** erkennt fehlende Multimedia-Komponenten (`ffmpeg`, `ffprobe` und Audio-Player) sowie die **ONNX-Runtime**-Dylib und unterstützt beim Laden und Installieren des Fehlenden.
- **Integrierter GitHub-Releases-Updater (`v0.3.0`):** ermöglicht das automatische Beobachten neuer Updates, die Prüfung auf `pablootero-cl/mrsee`, das Herunterladen und Anwenden des passenden `.zip`-Pakets sowie den Neustart per Klick (oder das Öffnen des Ordners bzw. der Releases-Seite bei manuellen Schritten).
- **Anpassbare Oberfläche, Desktop-Integration & Persistenz:** bietet Sprachauswahl (Spanisch, Englisch, Chinesisch, Französisch, Portugiesisch, Deutsch), **Dunkel**- und **Hell**-Themes, einen **Über**-Dialog, Desktop-/Menü-Integration sowie automatisches Speichern der Einstellungen.
- **Teststatus & Kompatibilität:** **MRSee** wurde unter **Linux Mint Cinnamon und Windows 11 getestet und geprüft**. Leider **konnte es nicht unter macOS getestet werden**, sollte aber **theoretisch funktionieren**, da es plattformübergreifend aufgebaut ist.

### Screenshots
![Screenshot auf Deutsch](screenshots/1_al.png)

### Technische Details
- **Architektur & Nebenläufigkeit:** `eframe`/`egui`-Oberfläche mit Mediendekodierung in Hintergrund-Threads (`std::thread`), koordiniert über ein atomares Abbruch-Flag (`AtomicBool`), synchronisierten geteilten Zustand und Texturaktualisierung im Speicher.
- **Lokale KI (Hintergrund entfernen):** Das quantisierte RMBG-1.4-Modell ist im Executable eingebettet (`include_bytes!`, ~44 MB); die ONNX-Runtime-Dylib (v1.32.0) wird neben dem Executable, in `mrsee-data/` erkannt oder bei Bedarf aus den offiziellen Releases von Microsoft/onnxruntime geladen und installiert. Die Inferenz läuft in einem CPU-Thread mit atomarer Lebensgarde: Stirbt der Thread, gibt die UI den Zustand frei und erlaubt einen erneuten Versuch.
- **Medien-Engines & Updater:** nutzt die Crate `image` für Bildoperationen und LUT-Tonwertkorrekturen im RAM, `rfd` für Ordner- und Speicherdialoge sowie `ureq` + `zip` + `tar` zum Prüfen und Entpacken von `.zip`-Release-Paketen von GitHub; bei Videos werden Dauer und Abmessungen mit `ffprobe` ermittelt und RGBA-Frames über Pipes (`rawvideo`) von `ffmpeg` gelesen.
- **Betriebssystemabhängige Persistenz:** speichert `theme`, `language` und `check_updates` als JSON (`config.json`): neben der ausführbaren Datei (`MRSee.exe`) unter **Windows**, unter `~/.config/mrsee/` bzw. `$XDG_CONFIG_HOME/mrsee/` unter **Linux** und unter `~/Library/Application Support/MRSee/` unter **macOS** (theoretisch).
- **Desktop-Integration & Schriftarten:** bettet das Symbol in Windows-Ressourcen ein, erstellt Verknüpfungen bzw. `.desktop`-Starteinträge (mit `%f` zum Öffnen von Dateien) je Betriebssystem und lädt verfügbare CJK-Systemschriftarten für chinesische Zeichen.

### Voraussetzungen
- **Betriebssysteme:** unter **Linux Mint Cinnamon und Windows 11 getestet**; **macOS** theoretisch unterstützt (nicht auf macOS getestet).
- **Laufzeitabhängigkeiten (Video & Audio):** `ffmpeg` und `ffprobe` (sowie `ffplay` oder `vlc` / `cvlc` für Audio). Bildanzeige und -bearbeitung laufen nativ.
- **KI-Abhängigkeit (Hintergrund entfernen):** die dynamische Bibliothek **ONNX Runtime 1.32.0** — MRSee sucht sie neben dem Executable und bietet an, sie bei Bedarf von GitHub zu laden und zu installieren. Das RMBG-1.4-Modell ist eingebettet (kein anfänglicher Download).
- **Build-Abhängigkeiten:** Rust-Toolchain (`cargo` und `rustc`) sowie die von `eframe`/`egui` benötigten Systembibliotheken. Unter **macOS** muss die Kompilierung nativ auf einem macOS-Rechner mit den Xcode Command Line Tools (`xcode-select --install`) erfolgen; Cross-Compiling für macOS unter Linux wird nicht unterstützt.

### Download, Kompilieren und Starten
- **Download (Releases):** [v0.3.0 von GitHub Releases herunterladen](https://github.com/pablootero-cl/mrsee/releases)
- **Aus dem Quellcode kompilieren und starten (Linux / macOS):**

```bash
cargo build --release
./target/release/mrsee
```

- **Nativ unter macOS kompilieren (theoretisch unterstützt, ungetestet):**

```bash
xcode-select --install
cargo build --release
./target/release/mrsee
```