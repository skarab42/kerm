//! Asynchronous serialized sidebar category single/batch-update and reorder task spawner.

use kerm_chat_api::{ChatClient, Subdomain, models::channel::ChannelCategory};
use kerm_chat_core::loader::{
    LoadError, update_channel_categories, update_channel_category, update_channel_category_order,
};
use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action_with, send_action};
use crate::action::{
    Action, WorkspaceAction,
    params::{CategoriesUpdateParams, CategoryOrderUpdateParams, CategoryUpdateParams},
};

/// Workspace and team key for FIFO serialization of sidebar category mutations.
pub(super) type CategoryTaskKey = (Subdomain, Uuid);

pub(super) enum CategoryTask {
    UpdateOne(CategoryUpdateParams),
    UpdateMany(CategoriesUpdateParams),
    Reorder(CategoryOrderUpdateParams),
}

impl CategoryTask {
    fn key(&self) -> CategoryTaskKey {
        match self {
            Self::UpdateOne(p) => (p.subdomain.clone(), p.team_id),
            Self::UpdateMany(p) => (p.subdomain.clone(), p.team_id),
            Self::Reorder(p) => (p.subdomain.clone(), p.team_id),
        }
    }
}

enum CategoryRollback {
    Single {
        category_id: String,
        rollback_collapsed: Option<bool>,
    },
    Categories(Vec<ChannelCategory>),
    Order(Vec<String>),
}

/// Serializes category mutations (`PUT .../categories/:id`, `PUT .../categories`, and
/// `PUT .../categories/order`) per `(subdomain, team_id)` in FIFO order so rapid toggles,
/// collapses, mutes, and reorders cannot overtake each other.
pub(super) fn spawn_category_task(ctx: &mut RuntimeContext, task: CategoryTask) {
    let Some(api) = ctx.api.clone() else {
        return;
    };
    let key = task.key();
    let tx = ctx.tx.clone();
    let env = ctx.env_display();
    ctx.category_tasks.spawn(
        key,
        async move { execute_category_task(&api, &env, task).await },
        move |action| async move { send_action(&tx, action).await },
    );
}

async fn execute_category_task(api: &ChatClient, env: &str, task: CategoryTask) -> Action {
    match run_category_task(api, task).await {
        Ok(ok_action) => Action::Workspace(ok_action),
        Err((generation, err, rollback)) => {
            load_error_to_action_with(&err, env, generation, |message| {
                Action::Workspace(rollback_to_action(generation, rollback, message))
            })
        }
    }
}

fn rollback_to_action(
    generation: u64,
    rollback: CategoryRollback,
    message: String,
) -> WorkspaceAction {
    match rollback {
        CategoryRollback::Single {
            category_id,
            rollback_collapsed,
        } => WorkspaceAction::CategoryUpdateFailed {
            generation,
            category_id,
            rollback_collapsed,
            message,
        },
        CategoryRollback::Categories(rollback_categories) => {
            WorkspaceAction::CategoriesUpdateFailed {
                generation,
                rollback_categories,
                message,
            }
        }
        CategoryRollback::Order(rollback_order) => WorkspaceAction::CategoryOrderUpdateFailed {
            generation,
            rollback_order,
            message,
        },
    }
}

async fn run_category_task(
    api: &ChatClient,
    task: CategoryTask,
) -> Result<WorkspaceAction, (u64, LoadError, CategoryRollback)> {
    match task {
        CategoryTask::UpdateOne(p) => {
            let category_id = p.category.id.clone();
            let category = update_channel_category(api, &p.subdomain, p.team_id, &p.category)
                .await
                .map_err(|err| {
                    (
                        p.generation,
                        err,
                        CategoryRollback::Single {
                            category_id,
                            rollback_collapsed: p.rollback_collapsed,
                        },
                    )
                })?;
            Ok(WorkspaceAction::CategoryUpdated {
                generation: p.generation,
                category,
                origin: p.origin,
            })
        }
        CategoryTask::UpdateMany(p) => {
            let categories = update_channel_categories(api, &p.subdomain, p.team_id, &p.categories)
                .await
                .map_err(|err| {
                    (
                        p.generation,
                        err,
                        CategoryRollback::Categories(p.rollback_categories),
                    )
                })?;
            Ok(WorkspaceAction::CategoriesUpdated {
                generation: p.generation,
                categories,
                origin: p.origin,
            })
        }
        CategoryTask::Reorder(p) => {
            let order = update_channel_category_order(api, &p.subdomain, p.team_id, &p.order)
                .await
                .map_err(|err| (p.generation, err, CategoryRollback::Order(p.rollback_order)))?;
            Ok(WorkspaceAction::CategoryOrderUpdated {
                generation: p.generation,
                order,
            })
        }
    }
}
