//! Asynchronous serialized sidebar category CRUD, batch-update, and reorder task spawner.

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::channel::{CategorySorting, ChannelCategory},
};
use kerm_chat_core::loader::{
    LoadError, LoadErrorKind, LoadErrorReason, create_channel_category, delete_channel_category,
    set_show_unread_section, update_channel_categories, update_channel_category,
    update_channel_category_order,
};
use rust_i18n::t;
use uuid::Uuid;

use super::{RuntimeContext, load_error_to_action_with, send_action};
use crate::action::{
    Action, WorkspaceAction,
    params::{
        CategoriesUpdateParams, CategoryOrderUpdateParams, CategoryUpdateParams,
        CreateCategoryParams, DeleteCategoryParams, SetShowUnreadSectionParams,
    },
};

/// Workspace and team key for FIFO serialization of sidebar category mutations.
pub(super) type CategoryTaskKey = (Subdomain, Uuid);

pub(super) enum CategoryTask {
    Create(CreateCategoryParams),
    Delete(DeleteCategoryParams),
    UpdateOne(CategoryUpdateParams),
    UpdateMany(CategoriesUpdateParams),
    Reorder(CategoryOrderUpdateParams),
    SetShowUnreadSection(SetShowUnreadSectionParams),
}

impl CategoryTask {
    fn key(&self) -> CategoryTaskKey {
        match self {
            Self::Create(p) => (p.subdomain.clone(), p.team_id),
            Self::Delete(p) => (p.subdomain.clone(), p.team_id),
            Self::UpdateOne(p) => (p.subdomain.clone(), p.team_id),
            Self::UpdateMany(p) => (p.subdomain.clone(), p.team_id),
            Self::Reorder(p) => (p.subdomain.clone(), p.team_id),
            Self::SetShowUnreadSection(p) => (p.subdomain.clone(), p.team_id),
        }
    }
}

enum CategoryRollback {
    Create {
        from_modal: bool,
        quota_limit: Option<u32>,
    },
    Delete {
        rollback_categories: Vec<ChannelCategory>,
        rollback_order: Vec<String>,
    },
    Single {
        category_id: String,
        rollback_collapsed: Option<bool>,
        rollback_display_name: Option<String>,
        rollback_sorting: Option<CategorySorting>,
    },
    Sidebar(SidebarRollback),
}

enum SidebarRollback {
    Categories(Vec<ChannelCategory>),
    Order(Vec<String>),
    ShowUnreadSection(bool),
}

/// Serializes category mutations (`POST .../categories`, `PUT .../categories/:id`,
/// `PUT .../categories`, `DELETE .../categories/:id`, and `PUT .../categories/order`) per
/// `(subdomain, team_id)` in FIFO order so rapid operations cannot overtake each other.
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
                Action::Workspace(rollback_to_action(generation, rollback, &err, message))
            })
        }
    }
}

fn rollback_to_action(
    generation: u64,
    rollback: CategoryRollback,
    err: &LoadError,
    message: String,
) -> WorkspaceAction {
    match rollback {
        CategoryRollback::Create {
            from_modal,
            quota_limit,
        } => WorkspaceAction::CategoryCreateFailed {
            generation,
            from_modal,
            message: format_create_error(err, quota_limit, message),
        },
        CategoryRollback::Delete {
            rollback_categories,
            rollback_order,
        } => WorkspaceAction::CategoryDeleteFailed {
            generation,
            rollback_categories,
            rollback_order,
            message,
        },
        CategoryRollback::Single {
            category_id,
            rollback_collapsed,
            rollback_display_name,
            rollback_sorting,
        } => WorkspaceAction::CategoryUpdateFailed {
            generation,
            category_id,
            rollback_collapsed,
            rollback_display_name,
            rollback_sorting,
            message,
        },
        CategoryRollback::Sidebar(rb) => rollback_sidebar_action(generation, rb, message),
    }
}

fn rollback_sidebar_action(
    generation: u64,
    rollback: SidebarRollback,
    message: String,
) -> WorkspaceAction {
    match rollback {
        SidebarRollback::Categories(rollback_categories) => {
            WorkspaceAction::CategoriesUpdateFailed {
                generation,
                rollback_categories,
                message,
            }
        }
        SidebarRollback::Order(rollback_order) => WorkspaceAction::CategoryOrderUpdateFailed {
            generation,
            rollback_order,
            message,
        },
        SidebarRollback::ShowUnreadSection(previous) => {
            WorkspaceAction::ShowUnreadSectionUpdateFailed {
                generation,
                previous,
                message,
            }
        }
    }
}

fn format_create_error(err: &LoadError, quota_limit: Option<u32>, fallback: String) -> String {
    if err.kind == LoadErrorKind::Forbidden || matches!(err.reason, LoadErrorReason::Conflict(_)) {
        if let Some(limit) = quota_limit {
            return t!("category_crud.quota_reached", limit = limit).into_owned();
        }
        return t!("category_crud.create_quota_or_forbidden").into_owned();
    }
    fallback
}

async fn run_category_task(
    api: &ChatClient,
    task: CategoryTask,
) -> Result<WorkspaceAction, (u64, LoadError, CategoryRollback)> {
    match task {
        CategoryTask::Create(p) => run_category_create(api, p).await,
        CategoryTask::Delete(p) => run_category_delete(api, p).await,
        CategoryTask::UpdateOne(p) => run_category_update_one(api, p).await,
        CategoryTask::UpdateMany(p) => {
            let rb = CategoryRollback::Sidebar(SidebarRollback::Categories(p.rollback_categories));
            let categories = update_channel_categories(api, &p.subdomain, p.team_id, &p.categories)
                .await
                .map_err(|err| (p.generation, err, rb))?;
            Ok(WorkspaceAction::CategoriesUpdated {
                generation: p.generation,
                categories,
                origin: p.origin,
            })
        }
        CategoryTask::Reorder(p) => {
            let rb = CategoryRollback::Sidebar(SidebarRollback::Order(p.rollback_order));
            let order = update_channel_category_order(api, &p.subdomain, p.team_id, &p.order)
                .await
                .map_err(|err| (p.generation, err, rb))?;
            Ok(WorkspaceAction::CategoryOrderUpdated {
                generation: p.generation,
                order,
            })
        }
        CategoryTask::SetShowUnreadSection(p) => {
            let rb = CategoryRollback::Sidebar(SidebarRollback::ShowUnreadSection(p.previous));
            set_show_unread_section(api, &p.subdomain, p.user_id, p.enabled)
                .await
                .map_err(|err| (p.generation, err, rb))?;
            Ok(WorkspaceAction::ShowUnreadSectionUpdated {
                generation: p.generation,
                enabled: p.enabled,
            })
        }
    }
}

async fn run_category_create(
    api: &ChatClient,
    p: CreateCategoryParams,
) -> Result<WorkspaceAction, (u64, LoadError, CategoryRollback)> {
    let rollback = CategoryRollback::Create {
        from_modal: p.from_modal,
        quota_limit: p.quota_limit,
    };
    let category = create_channel_category(api, &p.subdomain, p.team_id, &p.request)
        .await
        .map_err(|err| (p.generation, err, rollback))?;
    Ok(WorkspaceAction::CategoryCreated {
        generation: p.generation,
        category,
    })
}

async fn run_category_delete(
    api: &ChatClient,
    p: DeleteCategoryParams,
) -> Result<WorkspaceAction, (u64, LoadError, CategoryRollback)> {
    let rollback = CategoryRollback::Delete {
        rollback_categories: p.rollback_categories,
        rollback_order: p.rollback_order,
    };
    delete_channel_category(api, &p.subdomain, p.team_id, &p.category_id)
        .await
        .map_err(|err| (p.generation, err, rollback))?;
    Ok(WorkspaceAction::CategoryDeleted {
        generation: p.generation,
        category_id: p.category_id,
        display_name: p.display_name,
    })
}

async fn run_category_update_one(
    api: &ChatClient,
    p: CategoryUpdateParams,
) -> Result<WorkspaceAction, (u64, LoadError, CategoryRollback)> {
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
                    rollback_display_name: p.rollback_display_name,
                    rollback_sorting: p.rollback_sorting,
                },
            )
        })?;
    Ok(WorkspaceAction::CategoryUpdated {
        generation: p.generation,
        category,
        origin: p.origin,
    })
}
