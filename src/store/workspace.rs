//! The workspace switch only changes the desktop projection. Running jobs keep
//! their original project and workspace even when the desktop moves elsewhere.
use super::Store;
use anyhow::{Context, Result, ensure};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct View {
    pub session: Option<i64>,
    pub collapsed: HashSet<PathBuf>,
    pub sections: u8,
    pub page: String,
}

#[derive(Debug, Default)]
pub(crate) struct Space {
    pub id: i64,
    pub name: String,
    pub projects: usize,
    pub attention: usize,
}

#[derive(Debug, Default)]
pub(crate) struct Project {
    pub id: i64,
    pub name: String,
    pub pinned: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Catalog {
    pub spaces: Vec<Space>,
    pub active: i64,
    pub projects: HashMap<PathBuf, Project>,
    pub view: View,
}

#[derive(Clone, Debug)]
pub(crate) struct Setup {
    pub name: String,
    pub agent: String,
    pub profile: i64,
    pub host: Option<i64>,
}

#[derive(Debug)]
pub(crate) enum Action {
    Create(String, View),
    Switch(i64, View),
    Rename(i64, String),
    Delete(i64),
    Save(i64, View),
    Pin(PathBuf, bool),
    RenameProject(PathBuf, String),
    Add(PathBuf, Setup),
}

pub(crate) fn valid_name(s: &str) -> Result<&str> {
    let s = s.trim();
    ensure!(
        (1..=64).contains(&s.chars().count())
            && !s.contains(char::is_control)
            && !crate::redaction::sensitive(s),
        "名称应为 1–64 个字符，请勿填写凭据"
    );
    Ok(s)
}

impl Store {
    pub fn current_workspace(&self) -> Result<i64> {
        Ok(self
            .0
            .query_row("SELECT id FROM active_workspace", [], |r| r.get(0))?)
    }
    pub fn contains_project(&self, root: &Path) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM current_project WHERE root=?1)",
            [root.to_string_lossy()],
            |r| r.get(0),
        )?)
    }
    fn has_table(&self, table: &str) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1)",
            [table],
            |r| r.get(0),
        )?)
    }
    pub(crate) fn catalog(&self) -> Result<Catalog> {
        let (active, view): (i64, String) =
            self.0
                .query_row("SELECT id,view FROM active_workspace", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?;
        let attention = if self.has_table("bot_job")? {
            self.0
                .prepare_cached(
                    "SELECT p.workspace,count(*) FROM bot_job j JOIN project p ON p.root=j.root
                 WHERE j.state IN ('unassigned','approval','waiting') GROUP BY p.workspace",
                )?
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, usize>(1)?)))?
                .collect::<Result<HashMap<_, _>, _>>()?
        } else {
            HashMap::new()
        };
        let spaces = self
            .0
            .prepare_cached(
                "SELECT w.id,w.name,count(p.root) FROM workspace w
             LEFT JOIN project p ON w.id=p.workspace GROUP BY w.id ORDER BY w.id",
            )?
            .query_map([], |r| {
                let id = r.get(0)?;
                Ok(Space {
                    id,
                    name: r.get(1)?,
                    projects: r.get(2)?,
                    attention: attention.get(&id).copied().unwrap_or_default(),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let projects = self
            .0
            .prepare("SELECT root,id,name,pinned FROM current_project")?
            .query_map([], |r| {
                Ok((
                    PathBuf::from(r.get::<_, String>(0)?),
                    Project {
                        id: r.get(1)?,
                        name: r.get(2)?,
                        pinned: r.get(3)?,
                    },
                ))
            })?
            .collect::<Result<_, _>>()?;
        Ok(Catalog {
            active,
            spaces,
            projects,
            view: serde_json::from_str(&view)?,
        })
    }

    pub(crate) fn change_workspace(&self, action: Action) -> Result<()> {
        let tx = rusqlite::Transaction::new_unchecked(&self.0, TransactionBehavior::Immediate)?;
        let current = self.current_workspace()?;
        let switch = |id, view| -> Result<()> {
            tx.execute(
                "UPDATE workspace SET view=?1 WHERE id=?2",
                params![serde_json::to_string(&view)?, current],
            )?;
            tx.execute("UPDATE desktop SET workspace=?1", [id])
                .context("找不到工作区")?;
            Ok(())
        };
        match action {
            Action::Switch(id, view) => switch(id, view)?,
            Action::Create(name, view) => {
                tx.execute(
                    "INSERT INTO workspace(name) VALUES(?1)",
                    [valid_name(&name)?],
                )
                .context("工作区名称已存在")?;
                switch(tx.last_insert_rowid(), view)?;
            }
            Action::Rename(id, name) => {
                ensure!(
                    tx.execute(
                        "UPDATE workspace SET name=?1 WHERE id=?2",
                        params![valid_name(&name)?, id]
                    )
                    .context("工作区名称已存在")?
                        == 1,
                    "找不到工作区"
                );
            }
            Action::Save(id, view) => {
                tx.execute(
                    "UPDATE workspace SET view=?1 WHERE id=?2",
                    params![serde_json::to_string(&view)?, id],
                )?;
            }
            Action::Delete(id) => {
                ensure!(id != current, "请先切换到其他工作区");
                for (table, suffix) in [
                    ("project", ""),
                    ("host_config", ""),
                    ("bot_config", " AND archived=0"),
                ] {
                    if self.has_table(table)? {
                        ensure!(!tx.query_row(&format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE workspace=?1{suffix})"),[id],|r|r.get::<_,bool>(0))?,"请先移除工作区中的项目、助手和运行环境");
                    }
                }
                ensure!(
                    tx.execute("DELETE FROM workspace WHERE id=?1", [id])? == 1,
                    "找不到工作区"
                );
            }
            Action::RenameProject(root, name) => {
                ensure!(
                    tx.execute(
                        "UPDATE project SET name=?1 WHERE root=?2 AND workspace=?3",
                        params![valid_name(&name)?, root.to_string_lossy(), current]
                    )? == 1,
                    "找不到项目"
                );
            }
            Action::Pin(root, pin) => {
                tx.execute(
                    "UPDATE project SET pinned=?1 WHERE root=?2 AND workspace=?3",
                    params![pin, root.to_string_lossy(), current],
                )?;
            }
            Action::Add(..) => anyhow::bail!("请先检查项目目录"),
        }
        Ok(tx.commit()?)
    }

    /// Directory scans finish asynchronously. Bind explicit additions to the
    /// workspace that opened the picker, even if another one is now visible.
    pub(crate) fn add_project(&self, space: i64, root: &Path, name: &str) -> Result<Option<i64>> {
        let path = root.to_string_lossy();
        let id = self
            .0
            .query_row(
                "INSERT INTO project(root,workspace,name,seen)
             SELECT ?1,id,?2,1+(SELECT coalesce(max(seen),0) FROM project)
             FROM workspace WHERE id=?3 ON CONFLICT(root) DO NOTHING RETURNING id",
                params![path, valid_name(name)?, space],
                |r| r.get(0),
            )
            .optional()?;
        if id.is_none() {
            ensure!(
                !self.0.query_row(
                    "SELECT EXISTS(SELECT 1 FROM project WHERE root=?1 AND workspace<>?2)",
                    params![path, space],
                    |r| r.get::<_, bool>(0)
                )?,
                "项目已属于其他工作区"
            );
        }
        Ok(id)
    }

    pub fn visit(&self, root: &Path) -> Result<()> {
        // Assign the sidebar position only on first registration. Selecting
        // a project or starting a session must not move an existing row.
        self.0.execute(
            "INSERT INTO project(root,workspace,seen)
             SELECT ?1,id,1+(SELECT coalesce(max(seen),0) FROM project)
             FROM active_workspace WHERE NOT EXISTS(SELECT 1 FROM project WHERE root=?1)",
            [root.to_string_lossy()],
        )?;
        Ok(())
    }

    pub fn select_project(&self, root: &Path) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        self.visit(root)?;
        ensure!(self.contains_project(root)?, "项目已属于其他工作区");
        tx.execute(
            "UPDATE workspace SET selected=?1 WHERE id=(SELECT id FROM active_workspace)",
            [root.to_string_lossy()],
        )?;
        Ok(tx.commit()?)
    }
    pub fn selected_project(&self) -> Result<Option<PathBuf>> {
        Ok(self.0.query_row("SELECT selected FROM active_workspace WHERE selected IN (SELECT root FROM current_project)",[],|r|r.get::<_,String>(0)).optional()?.map(PathBuf::from))
    }
    pub fn roots(&self) -> Result<Vec<PathBuf>> {
        let mut stmt = self
            .0
            .prepare("SELECT root FROM current_project ORDER BY pinned DESC,seen DESC,id")?;
        Ok(stmt
            .query_map([], |r| Ok(PathBuf::from(r.get::<_, String>(0)?)))?
            .collect::<Result<_, _>>()?)
    }
    pub fn remove_project(&self, root: &Path) -> Result<()> {
        let tx = rusqlite::Transaction::new_unchecked(&self.0, TransactionBehavior::Immediate)?;
        let path = root.to_string_lossy();
        ensure!(self.contains_project(root)?, "找不到项目");
        if self.has_table("bot_job")? {
            ensure!(!tx.query_row("SELECT EXISTS(SELECT 1 FROM bot_job WHERE root=?1 AND state IN ('launching','running','waiting','approval','queued','planning','unassigned','blocked'))",[&path],|r|r.get::<_,bool>(0))?,"请先结束项目中未完成的任务");
        }
        tx.execute("DELETE FROM launches WHERE root=?1", [&path])?;
        tx.execute("DELETE FROM project WHERE root=?1", [&path])?;
        Ok(tx.commit()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selecting_and_revisiting_projects_preserves_sidebar_order() -> Result<()> {
        let db = Store::memory()?;
        let [a, b, c, d] = ["/a", "/b", "/c", "/d"].map(Path::new);
        db.select_project(a)?;
        db.visit(b)?;
        db.add_project(1, c, "C")?;
        assert_eq!(db.roots()?, [c, b, a]);

        db.select_project(a)?;
        db.visit(b)?;
        assert_eq!(db.selected_project()?.as_deref(), Some(a));
        assert_eq!(db.roots()?, [c, b, a]);

        db.change_workspace(Action::Pin(a.into(), true))?;
        db.change_workspace(Action::Pin(b.into(), true))?;
        db.add_project(1, d, "D")?;
        assert_eq!(db.roots()?, [b, a, d, c]);
        db.select_project(c)?;
        db.select_project(a)?;
        assert_eq!(db.roots()?, [b, a, d, c]);
        db.change_workspace(Action::Pin(b.into(), false))?;
        assert_eq!(db.roots()?, [a, d, c, b]);
        Ok(())
    }

    #[test]
    fn late_add_keeps_its_workspace_without_changing_the_active_project() -> Result<()> {
        let db = Store::memory()?;
        let path = Path::new("/delayed");
        db.change_workspace(Action::Create("Team".into(), View::default()))?;
        db.select_project(Path::new("/team"))?;
        let id = db.add_project(1, path, "Original")?.unwrap();
        assert_eq!(db.selected_project()?.as_deref(), Some(Path::new("/team")));
        assert!(!db.contains_project(path)?);
        assert!(db.add_project(2, path, "Duplicate").is_err());
        assert!(db.add_project(1, path, "Duplicate")?.is_none());
        db.change_workspace(Action::Switch(1, View::default()))?;
        let c = db.catalog()?;
        assert_eq!(c.projects[path].id, id);
        assert_eq!(c.projects[path].name, "Original");
        Ok(())
    }

    #[test]
    fn switching_scopes_the_library_but_keeps_workers_and_views() -> Result<()> {
        let db = Store::memory()?;
        let a = Path::new("/a");
        db.select_project(a)?;
        let id = db.create(a, "codex", &Default::default())?;
        db.change_workspace(Action::Create(
            "Team".into(),
            View {
                session: Some(id),
                ..Default::default()
            },
        ))?;
        assert!(db.roots()?.is_empty());
        assert!(db.launchable_sessions()?.is_empty());
        assert!(db.select_project(a).is_err());
        assert!(
            db.change_workspace(Action::Create("team".into(), View::default()))
                .is_err()
        );
        assert!(db.change_workspace(Action::Delete(1)).is_err());
        db.change_workspace(Action::Switch(1, View::default()))?;
        let c = db.catalog()?;
        assert_eq!(c.view.session, Some(id));
        assert_eq!(c.projects.len(), 1);
        assert!(c.projects.contains_key(a));
        assert_eq!(db.selected_project()?.as_deref(), Some(a));
        assert_eq!(db.launchable_sessions()?[0].id, id);
        db.remove_project(a)?;
        assert!(db.roots()?.is_empty());
        db.change_workspace(Action::Delete(2))?;
        assert_eq!(db.catalog()?.spaces.len(), 1);
        Ok(())
    }
}
