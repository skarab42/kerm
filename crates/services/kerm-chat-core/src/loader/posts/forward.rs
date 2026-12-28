//! Asynchronous kChat API loader for forwarding posts to existing channels or new 1-on-1 DMs.

use kerm_chat_api::{
    ChatClient, Subdomain,
    models::{channel::Channel, post::Post},
};
use tracing::info;
use uuid::Uuid;

use super::send_post;
use crate::loader::{LoadError, create_direct_channel};

/// Destination for forwarding a post.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForwardPostDestination {
    /// Forward into an existing channel, DM, or GM by its UUID.
    Channel(Uuid),
    /// Create or resolve a 1-on-1 DM channel between `me_id` and `peer_id`, then forward into it.
    NewDm {
        /// Authenticated user's UUID.
        me_id: Uuid,
        /// Target peer user's UUID.
        peer_id: Uuid,
    },
}

/// Result of forwarding a post to a channel or newly created 1-on-1 DM.
#[derive(Debug)]
pub struct ForwardedPostOutcome {
    /// Destination channel UUID where the forwarded post was created.
    pub channel_id: Uuid,
    /// Newly created/fetched DM channel when forwarding via [`ForwardPostDestination::NewDm`].
    pub created_dm: Option<Channel>,
    /// Created post returned by kChat.
    pub post: Post,
}

/// Forwards a post by creating a new post with `message` in `destination`.
///
/// When `destination` is [`ForwardPostDestination::NewDm`], first creates or resolves the 1-on-1
/// DM channel via [`create_direct_channel`] and returns it in
/// [`ForwardedPostOutcome::created_dm`].
///
/// # Errors
///
/// Returns [`LoadError`] if creating the DM channel or sending the forwarded post fails.
pub async fn forward_post(
    api: &ChatClient,
    subdomain: &Subdomain,
    destination: ForwardPostDestination,
    message: String,
) -> Result<ForwardedPostOutcome, LoadError> {
    let (channel_id, created_dm) = match destination {
        ForwardPostDestination::Channel(channel_id) => (channel_id, None),
        ForwardPostDestination::NewDm { me_id, peer_id } => {
            let dm = create_direct_channel(api, subdomain, me_id, peer_id).await?;
            (dm.id, Some(dm))
        }
    };
    let post = send_post(api, subdomain, channel_id, message, None).await?;
    info!(
        %channel_id,
        post_id = %post.id,
        created_dm = created_dm.is_some(),
        "post forwarded"
    );
    Ok(ForwardedPostOutcome {
        channel_id,
        created_dm,
        post,
    })
}
