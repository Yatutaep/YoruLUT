use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GradeSettings {
    pub base_lut: String,
    pub lut_intensity: f32,
    pub bloom: f32,
    pub bloom_threshold: f32,
    pub chromatic_aberration: f32,
    pub scanlines: f32,
    pub grain: f32,
    pub vignette: f32,
    pub contrast: f32,
    pub vibrance: f32,
    pub shadow_hue: f32,
    pub shadow_amt: f32,
    pub high_hue: f32,
    pub high_amt: f32,
    pub temperature: f32,
    pub tint: f32,
    pub hue_shift: f32,
    pub black_lift: f32,
    pub exposure: f32,
    pub gamma: f32,
    pub sharpness: f32,
    pub dither: f32,
}

impl Default for GradeSettings {
    fn default() -> Self {
        Self {
            base_lut: "cyberpunk_edgerunners".to_string(),
            lut_intensity: 0.78,
            bloom: 0.26,
            bloom_threshold: 0.62,
            chromatic_aberration: 0.15,
            scanlines: 0.08,
            grain: 0.06,
            vignette: 0.24,
            contrast: 1.06,
            vibrance: 0.18,
            shadow_hue: 0.56,
            shadow_amt: 0.0,
            high_hue: 0.90,
            high_amt: 0.0,
            temperature: 0.0,
            tint: 0.0,
            hue_shift: 0.0,
            black_lift: 0.0,
            exposure: 0.0,
            gamma: 1.0,
            sharpness: 0.16,
            dither: 0.35,
        }
    }
}

impl GradeSettings {
    pub fn sanitize(&mut self) {
        self.lut_intensity = self.lut_intensity.clamp(0.0, 1.0);
        self.bloom = self.bloom.clamp(0.0, 1.0);
        self.bloom_threshold = self.bloom_threshold.clamp(0.25, 0.95);
        self.chromatic_aberration = self.chromatic_aberration.clamp(0.0, 1.0);
        self.scanlines = self.scanlines.clamp(0.0, 1.0);
        self.grain = self.grain.clamp(0.0, 1.0);
        self.vignette = self.vignette.clamp(0.0, 1.0);
        self.contrast = self.contrast.clamp(0.7, 1.5);
        self.vibrance = self.vibrance.clamp(-0.5, 0.8);
        self.shadow_hue = self.shadow_hue.clamp(0.0, 1.0);
        self.shadow_amt = self.shadow_amt.clamp(0.0, 1.0);
        self.high_hue = self.high_hue.clamp(0.0, 1.0);
        self.high_amt = self.high_amt.clamp(0.0, 1.0);
        self.temperature = self.temperature.clamp(-1.0, 1.0);
        self.tint = self.tint.clamp(-1.0, 1.0);
        self.hue_shift = self.hue_shift.clamp(-0.5, 0.5);
        self.black_lift = self.black_lift.clamp(0.0, 0.25);
        self.exposure = self.exposure.clamp(-0.5, 0.5);
        self.gamma = self.gamma.clamp(0.75, 1.35);
        self.sharpness = self.sharpness.clamp(0.0, 1.0);
        self.dither = self.dither.clamp(0.0, 1.0);
    }

    pub fn for_builtin(preset_id: &str) -> Self {
        let mut g = Self {
            base_lut: preset_id.to_string(),
            ..Self::default()
        };
        match preset_id {
            "cyberpunk_edgerunners" => {
                g.lut_intensity = 0.78;
                g.bloom = 0.26;
                g.chromatic_aberration = 0.15;
                g.scanlines = 0.08;
                g.grain = 0.06;
                g.vignette = 0.24;
                g.contrast = 1.06;
                g.vibrance = 0.18;
            }
            "night_city_2077" => {
                g.lut_intensity = 0.80;
                g.bloom = 0.22;
                g.chromatic_aberration = 0.12;
                g.scanlines = 0.0;
                g.grain = 0.07;
                g.vignette = 0.22;
                g.contrast = 1.07;
                g.vibrance = 0.14;
            }
            "miku_twilight_neon" => {
                g.lut_intensity = 0.74;
                g.bloom = 0.28;
                g.chromatic_aberration = 0.10;
                g.scanlines = 0.0;
                g.grain = 0.04;
                g.vignette = 0.18;
                g.contrast = 1.04;
                g.vibrance = 0.20;
            }
            "blade_runner_2049" => {
                g.lut_intensity = 0.82;
                g.bloom = 0.30;
                g.chromatic_aberration = 0.08;
                g.scanlines = 0.0;
                g.grain = 0.12;
                g.vignette = 0.28;
                g.contrast = 1.03;
                g.vibrance = 0.08;
            }
            "synthwave_outrun" => {
                g.lut_intensity = 0.80;
                g.bloom = 0.34;
                g.chromatic_aberration = 0.18;
                g.scanlines = 0.18;
                g.grain = 0.06;
                g.vignette = 0.26;
                g.contrast = 1.08;
                g.vibrance = 0.24;
            }
            "kiroshi_optic" => {
                g.lut_intensity = 0.76;
                g.bloom = 0.18;
                g.chromatic_aberration = 0.24;
                g.scanlines = 0.28;
                g.grain = 0.10;
                g.vignette = 0.32;
                g.contrast = 1.06;
                g.vibrance = 0.10;
            }
            "none" => {
                g.lut_intensity = 0.0;
                g.bloom = 0.18;
                g.chromatic_aberration = 0.08;
                g.scanlines = 0.0;
                g.grain = 0.0;
                g.vignette = 0.14;
                g.contrast = 1.04;
                g.vibrance = 0.12;
            }
            _ => {
                g.lut_intensity = 0.84;
                g.bloom = 0.20;
                g.chromatic_aberration = 0.10;
                g.scanlines = 0.0;
                g.grain = 0.05;
                g.vignette = 0.18;
                g.contrast = 1.04;
                g.vibrance = 0.12;
            }
        }
        g
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CustomPreset {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub grade: GradeSettings,
}

impl Default for CustomPreset {
    fn default() -> Self {
        Self {
            id: "custom:preset".to_string(),
            name: "Custom Preset".to_string(),
            grade: GradeSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppPresetRule {
    pub exe: String,
    pub preset: String,
}

impl Default for AppPresetRule {
    fn default() -> Self {
        Self {
            exe: String::new(),
            preset: "cyberpunk_edgerunners".to_string(),
        }
    }
}

pub fn default_excluded_apps() -> Vec<String> {
    [
        "photoshop.exe",
        "lightroom.exe",
        "resolve.exe",
        "afterfx.exe",
        "premiere.exe",
        "figma.exe",
        "krita.exe",
        "blender.exe",
        "vlc.exe",
        "mpv.exe",
        "mpc-hc64.exe",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub enabled: bool,
    pub language: String,       // "ru" or "en"
    pub engine: String,         // "shader" or "matrix"
    pub quality_preset: String, // "low", "medium", "ultra", "custom"
    pub bloom_quality: u8,      // 0 = 1/8, 1 = 1/4, 2 = 1/2 + double blur
    pub protect_center_text: bool,
    pub all_monitors: bool,
    pub preset: String,
    #[serde(flatten)]
    pub grade: GradeSettings,
    pub split_preview: bool,
    pub split_pos: f32,
    pub show_hud_on_start: bool,
    pub fps_cap: u32, // 30, 60, 120, 144, 0 (uncapped)

    // Smart automation (v0.2.0)
    pub pause_on_fullscreen: bool,
    pub app_rules_enabled: bool,
    pub excluded_apps: Vec<String>,
    pub app_presets: Vec<AppPresetRule>,
    pub schedule_enabled: bool,
    pub day_start_hour: u8,
    pub evening_start_hour: u8,
    pub night_start_hour: u8,
    pub day_preset: String,
    pub evening_preset: String,
    pub night_preset: String,
    pub battery_saver: bool,

    pub custom_presets: Vec<CustomPreset>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            language: "ru".to_string(),
            engine: "shader".to_string(),
            quality_preset: "medium".to_string(),
            bloom_quality: 1,
            protect_center_text: true,
            all_monitors: true,
            preset: "cyberpunk_edgerunners".to_string(),
            grade: GradeSettings::for_builtin("cyberpunk_edgerunners"),
            split_preview: false,
            split_pos: 0.5,
            show_hud_on_start: true,
            fps_cap: 60,
            pause_on_fullscreen: false,
            app_rules_enabled: false,
            excluded_apps: default_excluded_apps(),
            app_presets: Vec::new(),
            schedule_enabled: false,
            day_start_hour: 7,
            evening_start_hour: 18,
            night_start_hour: 22,
            day_preset: "miku_twilight_neon".to_string(),
            evening_preset: "cyberpunk_edgerunners".to_string(),
            night_preset: "blade_runner_2049".to_string(),
            battery_saver: true,
            custom_presets: Vec::new(),
        }
    }
}

impl Config {
    pub fn apply_quality_profile(&mut self, profile: &str) {
        match profile {
            "low" => {
                self.quality_preset = "low".to_string();
                self.bloom_quality = 0; // 1/8 res
                self.fps_cap = 30;
                self.grade.sharpness = 0.0;
                self.grade.dither = 0.0;
            }
            "ultra" => {
                self.quality_preset = "ultra".to_string();
                self.bloom_quality = 2; // 1/2 res + double blur
                self.fps_cap = 144;
                self.grade.sharpness = 0.28;
                self.grade.dither = 0.50;
            }
            _ => {
                self.quality_preset = "medium".to_string();
                self.bloom_quality = 1; // 1/4 res
                self.fps_cap = 60;
                self.grade.sharpness = 0.16;
                self.grade.dither = 0.35;
            }
        }
    }

    pub fn bloom_divisor(&self) -> u32 {
        match self.bloom_quality {
            0 => 8,
            2 => 2,
            _ => 4,
        }
    }

    pub fn apply_preset(&mut self, id: &str) {
        if let Some(cp) = self.custom_presets.iter().find(|p| p.id == id).cloned() {
            self.preset = cp.id;
            self.grade = cp.grade;
            self.grade.sanitize();
            return;
        }
        // Preserve quality-related tuning (sharpness/dither) when browsing LUT presets
        let keep_sharp = self.grade.sharpness;
        let keep_dither = self.grade.dither;
        self.preset = id.to_string();
        self.grade = GradeSettings::for_builtin(id);
        self.grade.sharpness = keep_sharp;
        self.grade.dither = keep_dither;
    }

    pub fn is_custom_active(&self) -> bool {
        self.preset.starts_with("custom:")
            && self.custom_presets.iter().any(|p| p.id == self.preset)
    }

    pub fn active_custom_name(&self) -> Option<&str> {
        self.custom_presets
            .iter()
            .find(|p| p.id == self.preset)
            .map(|p| p.name.as_str())
    }

    pub fn next_suggested_custom_name(&self) -> String {
        let prefix = if self.language.eq_ignore_ascii_case("en") {
            "My Cyber"
        } else {
            "Мой Кибер"
        };
        for n in 1..=99 {
            let candidate = format!("{prefix} {n:02}");
            if !self
                .custom_presets
                .iter()
                .any(|p| p.name.eq_ignore_ascii_case(&candidate))
            {
                return candidate;
            }
        }
        prefix.to_string()
    }

    pub fn create_custom_preset(&mut self, raw_name: &str) -> CustomPreset {
        let name = raw_name.trim();
        let display = if name.is_empty() {
            self.next_suggested_custom_name()
        } else {
            name.to_string()
        };
        let base_slug: String = display
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();
        let trimmed_slug = base_slug.trim_matches('_');
        let slug = if trimmed_slug.is_empty() {
            "user".to_string()
        } else {
            trimmed_slug.to_string()
        };

        let mut id = format!("custom:{slug}");
        let mut suffix = 2usize;
        while self.custom_presets.iter().any(|p| p.id == id) {
            id = format!("custom:{slug}_{suffix}");
            suffix += 1;
        }

        let cp = CustomPreset {
            id: id.clone(),
            name: display,
            grade: self.grade.clone(),
        };
        self.custom_presets.push(cp.clone());
        self.preset = id;
        cp
    }

    pub fn update_active_custom_preset(&mut self) -> bool {
        if let Some(cp) = self
            .custom_presets
            .iter_mut()
            .find(|p| p.id == self.preset)
        {
            cp.grade = self.grade.clone();
            true
        } else {
            false
        }
    }

    pub fn rename_active_custom_preset(&mut self, raw_name: &str) -> bool {
        let trimmed = raw_name.trim();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(cp) = self
            .custom_presets
            .iter_mut()
            .find(|p| p.id == self.preset)
        {
            cp.name = trimmed.to_string();
            true
        } else {
            false
        }
    }

    pub fn delete_active_custom_preset(&mut self) -> bool {
        let Some(pos) = self.custom_presets.iter().position(|p| p.id == self.preset) else {
            return false;
        };
        self.custom_presets.remove(pos);
        self.apply_preset("cyberpunk_edgerunners");
        true
    }

    pub fn sanitize(&mut self) {
        self.grade.sanitize();
        if self.grade.base_lut.is_empty() {
            self.grade.base_lut = if self.preset.starts_with("custom:") {
                "cyberpunk_edgerunners".to_string()
            } else {
                self.preset.clone()
            };
        }
        for cp in &mut self.custom_presets {
            cp.grade.sanitize();
            if cp.grade.base_lut.is_empty() {
                cp.grade.base_lut = "none".to_string();
            }
        }
        self.split_pos = self.split_pos.clamp(0.05, 0.95);
        self.bloom_quality = self.bloom_quality.min(2);
        if !self.language.eq_ignore_ascii_case("en") {
            self.language = "ru".to_string();
        } else {
            self.language = "en".to_string();
        }
        if !self.engine.eq_ignore_ascii_case("matrix") {
            self.engine = "shader".to_string();
        } else {
            self.engine = "matrix".to_string();
        }
        self.day_start_hour %= 24;
        self.evening_start_hour %= 24;
        self.night_start_hour %= 24;
        if self.day_preset.is_empty() {
            self.day_preset = "miku_twilight_neon".to_string();
        }
        if self.evening_preset.is_empty() {
            self.evening_preset = "cyberpunk_edgerunners".to_string();
        }
        if self.night_preset.is_empty() {
            self.night_preset = "blade_runner_2049".to_string();
        }
    }

    pub fn is_app_excluded(&self, exe_name: &str) -> bool {
        self.excluded_apps
            .iter()
            .any(|p| crate::automation::matches_app_pattern(exe_name, p))
    }

    /// Toggles `exe_name` in `excluded_apps`. Returns `true` if added, `false` if removed.
    pub fn toggle_excluded_app(&mut self, exe_name: &str) -> bool {
        let trimmed = exe_name.trim();
        if let Some(pos) = self
            .excluded_apps
            .iter()
            .position(|p| crate::automation::matches_app_pattern(trimmed, p))
        {
            self.excluded_apps.remove(pos);
            false
        } else {
            self.excluded_apps.push(trimmed.to_ascii_lowercase());
            true
        }
    }

    pub fn find_app_preset(&self, exe_name: &str) -> Option<&str> {
        self.app_presets
            .iter()
            .find(|r| crate::automation::matches_app_pattern(exe_name, &r.exe))
            .map(|r| r.preset.as_str())
    }

    pub fn primary_config_path() -> PathBuf {
        if let Some(home) = std::env::var_os("USERPROFILE") {
            return PathBuf::from(home)
                .join(".config")
                .join("yorulut")
                .join("config.toml");
        }
        PathBuf::from("config.toml")
    }

    pub fn local_config_path() -> PathBuf {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let candidate = dir.join("config.toml");
                if candidate.exists() {
                    return candidate;
                }
            }
        }
        PathBuf::from("config.toml")
    }

    pub fn load_or_create() -> (Self, PathBuf) {
        let local = Self::local_config_path();
        let primary = Self::primary_config_path();

        if local.exists() {
            if let Some(cfg) = Self::try_load(&local) {
                return (cfg, local);
            }
        }
        if primary.exists() {
            if let Some(cfg) = Self::try_load(&primary) {
                return (cfg, primary);
            }
        }

        let cfg = Self::default();
        let target = if Path::new("Cargo.toml").exists() {
            PathBuf::from("config.toml")
        } else {
            primary
        };
        let _ = Self::save_to(&cfg, &target);
        (cfg, target)
    }

    pub fn try_load(path: &Path) -> Option<Self> {
        let text = fs::read_to_string(path).ok()?;
        let mut cfg = toml::from_str::<Self>(&text).ok()?;
        cfg.sanitize();
        Some(cfg)
    }

    pub fn save_to(cfg: &Self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let content = toml::to_string_pretty(cfg)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        fs::write(path, content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_profiles_configure_bloom_and_fps() {
        let mut cfg = Config::default();
        cfg.apply_quality_profile("low");
        assert_eq!(cfg.bloom_divisor(), 8);
        assert_eq!(cfg.fps_cap, 30);

        cfg.apply_quality_profile("ultra");
        assert_eq!(cfg.bloom_divisor(), 2);
        assert_eq!(cfg.fps_cap, 144);
        assert!(cfg.grade.sharpness > 0.2);
    }

    #[test]
    fn custom_preset_crud_and_roundtrip() {
        let mut cfg = Config::default();
        cfg.grade.base_lut = "none".to_string();
        cfg.grade.shadow_hue = 0.52;
        cfg.grade.shadow_amt = 0.75;
        cfg.grade.exposure = 0.15;
        cfg.grade.gamma = 1.12;

        let created = cfg.create_custom_preset("Ночной Токио");
        assert!(cfg.is_custom_active());
        assert_eq!(created.name, "Ночной Токио");

        cfg.grade.bloom = 0.60;
        assert!(cfg.update_active_custom_preset());

        assert!(cfg.rename_active_custom_preset("Неон Закат"));
        assert_eq!(cfg.active_custom_name(), Some("Неон Закат"));

        let text = toml::to_string_pretty(&cfg).unwrap();
        let parsed: Config = toml::from_str(&text).unwrap();
        assert_eq!(parsed.custom_presets[0].name, "Неон Закат");
        assert!((parsed.custom_presets[0].grade.exposure - 0.15).abs() < 1e-4);

        assert!(cfg.delete_active_custom_preset());
        assert!(cfg.custom_presets.is_empty());
    }

    #[test]
    fn automation_rules_and_exclusions_work() {
        let mut cfg = Config::default();
        assert!(cfg.is_app_excluded("Photoshop.exe"));
        assert!(!cfg.is_app_excluded("notepad.exe"));
        assert!(cfg.toggle_excluded_app("Notepad.exe"));
        assert!(cfg.is_app_excluded("notepad.exe"));
        assert!(!cfg.toggle_excluded_app("notepad.exe"));
        assert!(!cfg.is_app_excluded("notepad.exe"));

        cfg.app_presets.push(AppPresetRule {
            exe: "cyberpunk".to_string(),
            preset: "night_city_2077".to_string(),
        });
        assert_eq!(
            cfg.find_app_preset("Cyberpunk2077.exe"),
            Some("night_city_2077")
        );
    }
}
