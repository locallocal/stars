//! The workspace switch only changes the desktop projection. Running jobs keep
//! their original project and workspace even when the desktop moves elsewhere.
use super::Store;
use crate::bots::Avatar;
use anyhow::{Context, Result, ensure};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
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
    pub details: ProjectDetails,
    pub pinned: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ProjectDetails {
    pub name: String,
    pub description: String,
    pub logo: Option<Arc<[u8]>>,
}

impl ProjectDetails {
    pub fn validate(&self) -> Result<()> {
        valid_name(&self.name)?;
        let description = self.description.trim();
        ensure!(
            description.chars().count() <= 512
                && !description.contains(char::is_control)
                && !crate::redaction::sensitive(description),
            "项目描述应在 512 个字符以内，请勿填写凭据"
        );
        ensure!(
            self.logo.as_deref().is_none_or(Avatar::thumbnail),
            "项目图标无效"
        );
        Ok(())
    }

    fn write(&self, tx: &rusqlite::Transaction<'_>, id: i64) -> Result<()> {
        tx.execute(
            "INSERT INTO project_details(project, description, logo) VALUES(?1,?2,?3)
             ON CONFLICT(project) DO UPDATE SET description=excluded.description, logo=excluded.logo",
            params![id, self.description.trim(), self.logo.as_deref()],
        )?;
        Ok(())
    }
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
    pub details: ProjectDetails,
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
    EditProject(PathBuf, ProjectDetails),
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
            .prepare(
                "SELECT p.root,p.id,p.name,p.pinned,coalesce(d.description,''),
                     CASE WHEN length(d.logo)<=?1 THEN d.logo END
                 FROM current_project p LEFT JOIN project_details d ON d.project=p.id",
            )?
            .query_map([Avatar::MAX_BYTES], |r| {
                let logo = r
                    .get_ref(5)?
                    .as_blob()
                    .ok()
                    .filter(|bytes| Avatar::thumbnail(bytes))
                    .map(Arc::from);
                Ok((
                    PathBuf::from(r.get::<_, String>(0)?),
                    Project {
                        id: r.get(1)?,
                        details: ProjectDetails {
                            name: r.get(2)?,
                            description: r.get(4)?,
                            logo,
                        },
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
            Action::EditProject(root, details) => {
                details.validate()?;
                let id = tx
                    .query_row(
                        "UPDATE project SET name=?1 WHERE root=?2 AND workspace=?3 RETURNING id",
                        params![details.name.trim(), root.to_string_lossy(), current],
                        |r| r.get(0),
                    )
                    .optional()?
                    .context("找不到项目")?;
                details.write(&tx, id)?;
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
    pub(crate) fn add_project(
        &self,
        space: i64,
        root: &Path,
        details: &ProjectDetails,
    ) -> Result<Option<i64>> {
        details.validate()?;
        let path = root.to_string_lossy();
        let tx = self.0.unchecked_transaction()?;
        let id = tx
            .query_row(
                "INSERT INTO project(root,workspace,name,seen)
             SELECT ?1,id,?2,1+(SELECT coalesce(max(seen),0) FROM project)
             FROM workspace WHERE id=?3 ON CONFLICT(root) DO NOTHING RETURNING id",
                params![path, details.name.trim(), space],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = id {
            details.write(&tx, id)?;
        } else {
            ensure!(
                !tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM project WHERE root=?1 AND workspace<>?2)",
                    params![path, space],
                    |r| r.get::<_, bool>(0)
                )?,
                "项目已属于其他工作区"
            );
        }
        tx.commit()?;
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

    fn details(name: &str) -> ProjectDetails {
        ProjectDetails {
            name: name.into(),
            ..Default::default()
        }
    }

    #[test]
    fn project_details_are_scoped_and_never_replaced_by_a_duplicate_scan() -> Result<()> {
        let db = Store::memory()?;
        let root = Path::new("/test");
        let initial = ProjectDetails {
            description: "检查本地构建".into(),
            ..details("Stars")
        };
        let id = db.add_project(1, root, &initial)?.unwrap();
        assert!(db.add_project(1, root, &details("Duplicate"))?.is_none());
        assert_eq!(db.catalog()?.projects[root].details, initial);
        let edit = |description: &str, logo| {
            Action::EditProject(
                root.into(),
                ProjectDetails {
                    name: "Changed".into(),
                    description: description.into(),
                    logo,
                },
            )
        };
        for invalid in [
            edit("test", Some(b"invalid".as_slice().into())),
            edit("token=abc", None),
            edit(&"项".repeat(513), None),
        ] {
            assert!(db.change_workspace(invalid).is_err());
        }
        db.change_workspace(Action::Create("Other".into(), View::default()))?;
        assert!(
            db.change_workspace(edit("Another workspace", None))
                .is_err()
        );
        db.change_workspace(Action::Switch(1, View::default()))?;
        assert_eq!(db.catalog()?.projects[root].details, initial);
        db.change_workspace(edit("", None))?;
        assert_eq!(db.catalog()?.projects[root].id, id);
        assert_eq!(db.catalog()?.projects[root].details, details("Changed"));
        db.remove_project(root)?;
        assert_eq!(
            db.0.query_row("SELECT count(*) FROM project_details", [], |r| r
                .get::<_, i64>(0))?,
            0
        );
        db.visit(root)?;
        assert_eq!(
            db.catalog()?.projects[root].details,
            ProjectDetails::default()
        );
        Ok(())
    }

    #[test]
    fn selecting_and_revisiting_projects_preserves_sidebar_order() -> Result<()> {
        let db = Store::memory()?;
        let [a, b, c, d] = ["/a", "/b", "/c", "/d"].map(Path::new);
        db.select_project(a)?;
        db.visit(b)?;
        db.add_project(1, c, &details("C"))?;
        assert_eq!(db.roots()?, [c, b, a]);

        db.select_project(a)?;
        db.visit(b)?;
        assert_eq!(db.selected_project()?.as_deref(), Some(a));
        assert_eq!(db.roots()?, [c, b, a]);

        db.change_workspace(Action::Pin(a.into(), true))?;
        db.change_workspace(Action::Pin(b.into(), true))?;
        db.add_project(1, d, &details("D"))?;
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
        let id = db.add_project(1, path, &details("Original"))?.unwrap();
        assert_eq!(db.selected_project()?.as_deref(), Some(Path::new("/team")));
        assert!(!db.contains_project(path)?);
        assert!(db.add_project(2, path, &details("Duplicate")).is_err());
        assert!(db.add_project(1, path, &details("Duplicate"))?.is_none());
        db.change_workspace(Action::Switch(1, View::default()))?;
        let c = db.catalog()?;
        assert_eq!(c.projects[path].id, id);
        assert_eq!(c.projects[path].details.name, "Original");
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
