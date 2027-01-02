//! Desktop avatars are scoped to an assistant, independent of its runtime.
use super::{Bot, Desk};
use anyhow::{Result, ensure};
use rusqlite::{Connection, Transaction, TransactionBehavior, params, types::ValueRef};
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Avatar {
    #[default]
    Agent,
    Builtin(u8),
    Custom(Arc<[u8]>),
}

impl Avatar {
    pub const BUILTIN_COUNT: u8 = 8;
    pub const MAX_BYTES: usize = 128 * 1024;
    pub const MAX_SIDE: u32 = 256;

    // The picker re-encodes the image. Check the envelope and IHDR before
    // handing stored thumbnails to the renderer, including after a restart.
    pub(crate) fn thumbnail(png: &[u8]) -> bool {
        png.len() <= Self::MAX_BYTES
            && png.starts_with(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR")
            && png.ends_with(b"\x00\x00\x00\x00IEND\xaeB\x60\x82")
            && png.get(16..24).is_some_and(|size| {
                size.as_chunks::<4>()
                    .0
                    .iter()
                    .all(|&bytes| (1..=Self::MAX_SIDE).contains(&u32::from_be_bytes(bytes)))
            })
    }

    pub(super) fn write(&self, tx: &Transaction<'_>, bot: i64) -> Result<()> {
        let (builtin, png) = match self {
            Self::Agent => {
                tx.execute("DELETE FROM bot_avatar WHERE bot=?1", [bot])?;
                return Ok(());
            }
            Self::Builtin(index) => {
                ensure!(*index < Self::BUILTIN_COUNT, "助手头像无效");
                (Some(*index), None)
            }
            Self::Custom(bytes) => {
                ensure!(Self::thumbnail(bytes), "助手头像无效");
                (None, Some(bytes.as_ref()))
            }
        };
        tx.execute(
            "INSERT INTO bot_avatar(bot,builtin,png) VALUES(?1,?2,?3)
             ON CONFLICT(bot) DO UPDATE SET builtin=excluded.builtin,png=excluded.png",
            params![bot, builtin, png],
        )?;
        Ok(())
    }
}

impl Desk {
    pub(super) fn set_avatar(&self, id: i64, avatar: Avatar) -> Result<String> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)?;
        let bot = self.bot(id)?;
        ensure!(!bot.is_project(), "项目 Bot 由项目管理");
        avatar.write(&tx, id)?;
        tx.commit()?;
        self.avatars.borrow_mut().set(bot.workspace, id, &avatar);
        Ok("已保存助手配置".into())
    }
}

// The scheduler is the sole writer. Only retain one workspace's thumbnails
// and share their backing bytes between consecutive UI snapshots.
#[derive(Default)]
pub(super) struct Cache {
    workspace: Option<i64>,
    entries: HashMap<i64, Avatar>,
}

impl Cache {
    pub(super) fn set(&mut self, workspace: i64, bot: i64, avatar: &Avatar) {
        if self.workspace == Some(workspace) {
            if matches!(avatar, Avatar::Agent) {
                self.entries.remove(&bot);
            } else {
                self.entries.insert(bot, avatar.clone());
            }
        }
    }

    pub(super) fn populate(
        &mut self,
        db: &Connection,
        workspace: i64,
        bots: &mut [Bot],
    ) -> Result<()> {
        if self.workspace != Some(workspace) {
            let mut query = db.prepare_cached(
                "SELECT a.bot,a.builtin,CASE WHEN length(a.png)<=?2 THEN a.png END
                 FROM bot_avatar a JOIN bot_config b ON a.bot=b.id
                 WHERE b.workspace=?1 AND b.archived=0 AND b.root IS NULL",
            )?;
            let mut rows = query.query(params![workspace, Avatar::MAX_BYTES])?;
            let mut entries = HashMap::new();
            while let Some(row) = rows.next()? {
                let avatar = match (row.get_ref(1)?, row.get_ref(2)?) {
                    (ValueRef::Integer(index), ValueRef::Null)
                        if (0..i64::from(Avatar::BUILTIN_COUNT)).contains(&index) =>
                    {
                        Avatar::Builtin(index as u8)
                    }
                    (ValueRef::Null, ValueRef::Blob(png)) if Avatar::thumbnail(png) => {
                        Avatar::Custom(Arc::from(png))
                    }
                    _ => continue,
                };
                entries.insert(row.get(0)?, avatar);
            }
            self.workspace = Some(workspace);
            self.entries = entries;
        }
        for bot in bots {
            if let Some(avatar) = self.entries.get(&bot.id) {
                bot.avatar = avatar.clone();
            }
        }
        Ok(())
    }
}
