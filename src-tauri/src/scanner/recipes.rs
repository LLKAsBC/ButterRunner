use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DetectRules {
    #[serde(default)]
    pub any_files: Vec<String>,
    #[serde(default)]
    pub all_files: Vec<String>,
    #[serde(default)]
    pub any_globs: Vec<String>,
    #[serde(default)]
    pub dir_names: Vec<String>,
    #[serde(default)]
    pub exe_contains: Vec<String>,
    #[serde(default)]
    pub pe_imports: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExeHints {
    #[serde(default)]
    pub prefer_exact: Vec<String>,
    #[serde(default)]
    pub prefer_globs: Vec<String>,
    #[serde(default)]
    pub ignore_globs: Vec<String>,
    #[serde(default)]
    pub penalize_keywords: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProtonPreset {
    #[serde(default = "default_locale")]
    pub recommended_locale: String,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub optional_winetricks: Vec<String>,
    #[serde(default)]
    pub tips: String,
}

fn default_locale() -> String {
    "ja_JP.UTF-8".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineRecipe {
    pub id: String,
    pub name: String,
    pub priority: i32,
    #[serde(default)]
    pub detect: DetectRules,
    #[serde(default)]
    pub exe_hints: ExeHints,
    #[serde(default = "default_runner")]
    pub default_runner: String,
    #[serde(default)]
    pub native_runner: Option<String>,
    #[serde(default)]
    pub mtool_incompatible_native: bool,
    #[serde(default)]
    pub proton_preset: ProtonPreset,
    #[serde(default)]
    pub save_hints: Vec<String>,
}

fn default_runner() -> String {
    "proton".into()
}

/// Resolve the built-in `recipes/` directory during dev, tests, or packaged AppImage runs.
pub fn find_builtin_recipes_dir(resource_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(res) = resource_dir {
        for rel in ["recipes", "_up_/recipes"] {
            let p = res.join(rel);
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_recipes = manifest_dir.parent().map(|p| p.join("recipes"));
    if let Some(ref p) = workspace_recipes {
        if p.is_dir() {
            return Some(p.clone());
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            for rel in [
                "recipes",
                "../recipes",
                "../lib/ButterRunner/recipes",
                "../lib/butter-runner/recipes",
            ] {
                let candidate = parent.join(rel);
                if candidate.is_dir() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// Load recipes from built-in directory and overlay user overrides from `user_dir`.
/// Returned list is sorted by `priority` descending.
pub fn load_recipes(builtin_dir: Option<&Path>, user_dir: Option<&Path>) -> AppResult<Vec<EngineRecipe>> {
    let mut map: BTreeMap<String, EngineRecipe> = BTreeMap::new();

    for dir in [builtin_dir, user_dir].into_iter().flatten() {
        if !dir.is_dir() {
            continue;
        }
        let entries = fs::read_dir(dir)?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if path.file_name().and_then(|s| s.to_str()) == Some("schema.json") {
                continue;
            }
            let raw = fs::read_to_string(&path)?;
            let recipe: EngineRecipe = serde_json::from_str(&raw).map_err(|e| {
                AppError::InvalidInput(format!("配方文件解析失败 {:?}: {}", path, e))
            })?;
            map.insert(recipe.id.clone(), recipe);
        }
    }

    let mut list: Vec<EngineRecipe> = map.into_values().collect();
    list.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.id.cmp(&b.id)));
    Ok(list)
}

pub fn find_recipe_by_id<'a>(recipes: &'a [EngineRecipe], id: &str) -> Option<&'a EngineRecipe> {
    recipes.iter().find(|r| r.id == id)
}
