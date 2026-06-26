use chrono::{Local, Timelike};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

enum AudioCommand {
    Play { path: PathBuf, device_index: usize },
    Stop,
}

struct AudioDevice {
    index: usize,
    name: String,
    device: cpal::Device,
}

struct BellApp {
    current_time: String,
    devices: Vec<AudioDevice>,
    selected_device: usize,
    alarm_hour: u32,
    alarm_minute: u32,
    alarm_enabled: bool,
    alarm_triggered: bool,
    sound_path: Option<PathBuf>,
    status: String,
    audio_tx: Sender<AudioCommand>,
    last_second: u32,
}

impl BellApp {
    fn new(audio_tx: Sender<AudioCommand>) -> Self {
        let devices = enumerate_audio_devices();
        let selected_device = if devices.is_empty() { 0 } else { 0 };

        Self {
            current_time: String::new(),
            devices,
            selected_device,
            alarm_hour: 8,
            alarm_minute: 0,
            alarm_enabled: false,
            alarm_triggered: false,
            sound_path: None,
            status: "就绪".to_string(),
            audio_tx,
            last_second: 61,
        }
    }

    fn refresh_time(&mut self) {
        let now = Local::now();
        self.current_time = now.format("%H:%M:%S").to_string();

        let second = now.second();
        if second != self.last_second {
            self.last_second = second;
            self.check_alarm(now.hour(), now.minute(), now.second());
        }
    }

    fn check_alarm(&mut self, hour: u32, minute: u32, second: u32) {
        if !self.alarm_enabled || self.sound_path.is_none() {
            return;
        }

        if hour == self.alarm_hour && minute == self.alarm_minute && second == 0 {
            if !self.alarm_triggered {
                self.alarm_triggered = true;
                self.status = "正在打铃...".to_string();
                self.play_sound();
            }
        } else {
            self.alarm_triggered = false;
        }
    }

    fn play_sound(&self) {
        if let Some(ref path) = self.sound_path {
            if self.selected_device < self.devices.len() {
                let _ = self.audio_tx.send(AudioCommand::Play {
                    path: path.clone(),
                    device_index: self.devices[self.selected_device].index,
                });
            }
        }
    }
}

impl eframe::App for BellApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.refresh_time();
        ctx.request_repaint_after(std::time::Duration::from_millis(200));

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.heading("打铃程序");
                ui.add_space(20.0);

                // 时间显示
                ui.label(
                    egui::RichText::new(&self.current_time)
                        .size(64.0)
                        .monospace()
                        .strong(),
                );
                ui.add_space(20.0);

                // 声卡选择
                ui.group(|ui| {
                    ui.set_min_width(400.0);
                    ui.heading("音频输出设备");
                    ui.add_space(8.0);

                    if self.devices.is_empty() {
                        ui.label("未检测到音频输出设备");
                    } else {
                        let device_names: Vec<String> =
                            self.devices.iter().map(|d| d.name.clone()).collect();

                        egui::ComboBox::from_label("选择声卡")
                            .selected_text(
                                self.devices
                                    .get(self.selected_device)
                                    .map(|d| d.name.as_str())
                                    .unwrap_or("未选择"),
                            )
                            .show_ui(ui, |ui| {
                                for (i, name) in device_names.iter().enumerate() {
                                    ui.selectable_value(&mut self.selected_device, i, name);
                                }
                            });
                    }
                });

                ui.add_space(15.0);

                // 铃声设置
                ui.group(|ui| {
                    ui.set_min_width(400.0);
                    ui.heading("铃声设置");
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        if ui.button("选择铃声文件 (.wav)").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("WAV 音频", &["wav"])
                                .pick_file()
                            {
                                self.sound_path = Some(path.clone());
                                self.status = format!("已选择: {}", path.display());
                            }
                        }
                        if let Some(ref path) = self.sound_path {
                            ui.label(format!("{}", path.file_name().unwrap_or_default().to_string_lossy()));
                        } else {
                            ui.label("未选择");
                        }
                    });

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("测试播放").clicked() {
                            self.play_sound();
                            self.status = "测试播放...".to_string();
                        }
                        if ui.button("停止播放").clicked() {
                            let _ = self.audio_tx.send(AudioCommand::Stop);
                            self.status = "播放已停止".to_string();
                        }
                    });
                });

                ui.add_space(15.0);

                // 定时设置
                ui.group(|ui| {
                    ui.set_min_width(400.0);
                    ui.heading("定时打铃");
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.label("时间:");
                        ui.add(egui::DragValue::new(&mut self.alarm_hour).range(0..=23).suffix(" 时"));
                        ui.add(egui::DragValue::new(&mut self.alarm_minute).range(0..=59).suffix(" 分"));
                    });

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.alarm_enabled, "启用定时打铃");
                        if self.alarm_enabled {
                            ui.label(
                                egui::RichText::new("● 已启用")
                                    .color(egui::Color32::GREEN),
                            );
                        }
                    });
                });

                ui.add_space(20.0);
                ui.label(egui::RichText::new(&self.status).size(14.0));
            });
        });
    }
}

fn enumerate_audio_devices() -> Vec<AudioDevice> {
    let host = cpal::default_host();
    let mut result = Vec::new();
    let mut index = 0;

    match host.output_devices() {
        Ok(devices) => {
            for device in devices {
                if let Ok(name) = device.name() {
                    result.push(AudioDevice {
                        index,
                        name,
                        device,
                    });
                    index += 1;
                }
            }
        }
        Err(e) => {
            eprintln!("无法枚举音频设备: {}", e);
        }
    }

    result
}

fn audio_thread(rx: std::sync::mpsc::Receiver<AudioCommand>) {
    let host = cpal::default_host();
    let mut current_stream: Option<cpal::Stream> = None;

    loop {
        match rx.recv() {
            Ok(AudioCommand::Play { path, device_index }) => {
                // 停止之前的播放
                drop(current_stream.take());

                let devices: Vec<_> = match host.output_devices() {
                    Ok(d) => d.filter(|d| d.name().is_ok()).collect(),
                    Err(_) => continue,
                };

                let device = match devices.into_iter().nth(device_index) {
                    Some(d) => d,
                    None => continue,
                };

                let config = match device.default_output_config() {
                    Ok(c) => c,
                    Err(_) => continue,
                };

                let reader = match hound::WavReader::open(&path) {
                    Ok(r) => r,
                    Err(_) => continue,
                };

                let spec = reader.spec();
                let samples: Vec<f32> = reader
                    .into_samples::<i16>()
                    .filter_map(|s| s.ok())
                    .map(|s| s as f32 / i16::MAX as f32)
                    .collect();

                let sample_rate = spec.sample_rate;
                let channels = spec.channels as usize;
                let samples_arc = Arc::new(Mutex::new(samples));
                let pos = Arc::new(Mutex::new(0usize));

                let s = samples_arc.clone();
                let p = pos.clone();

                let stream_result = match config.sample_format() {
                    cpal::SampleFormat::F32 => device.build_output_stream(
                        &config.config(),
                        move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                            let mut samples = s.lock().unwrap();
                            let mut pos = p.lock().unwrap();
                            for frame in data.chunks_mut(channels) {
                                for ch in 0..channels {
                                    frame[ch] = if *pos < samples.len() {
                                        let val = samples[*pos];
                                        *pos += 1;
                                        val
                                    } else {
                                        0.0
                                    };
                                }
                            }
                        },
                        move |err| eprintln!("音频流错误: {}", err),
                        None,
                    ),
                    _ => device.build_output_stream(
                        &config.config(),
                        move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                            let mut samples = s.lock().unwrap();
                            let mut pos = p.lock().unwrap();
                            for frame in data.chunks_mut(channels) {
                                for ch in 0..channels {
                                    frame[ch] = if *pos < samples.len() {
                                        let val = samples[*pos];
                                        *pos += 1;
                                        val
                                    } else {
                                        0.0
                                    };
                                }
                            }
                        },
                        move |err| eprintln!("音频流错误: {}", err),
                        None,
                    ),
                };

                if let Ok(stream) = stream_result {
                    let _ = stream.play();
                    current_stream = Some(stream);
                }
            }
            Ok(AudioCommand::Stop) => {
                drop(current_stream.take());
            }
            Err(_) => break,
        }
    }
}

fn setup_chinese_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    let font_paths = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyhbd.ttc",
        r"C:\Windows\Fonts\simsun.ttc",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simkai.ttf",
    ];

    for path in &font_paths {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "chinese".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "chinese".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("chinese".to_owned());
            break;
        }
    }

    ctx.set_fonts(fonts);
}

fn main() -> eframe::Result {
    let (tx, rx) = channel::<AudioCommand>();

    thread::spawn(move || {
        audio_thread(rx);
    });

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([520.0, 480.0])
            .with_resizable(false),
        ..Default::default()
    };

    eframe::run_native(
        "打铃程序",
        options,
        Box::new(|cc| {
            setup_chinese_fonts(&cc.egui_ctx);
            Ok(Box::new(BellApp::new(tx)))
        }),
    )
}
