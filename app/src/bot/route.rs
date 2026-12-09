//! Deciding what a message is for, by who sent it.
//!
//! | Sender | Handled |
//! |--------|---------|
//! | A person | new members, then commands and message handlers, then raw handlers |
//! | An anonymous admin | the members they add, and their commands |
//! | Any other bot or channel | only the members it adds |
//!
//! Later modules add what happens by registering [`Hooks`].

use std::collections::BTreeMap;
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::task::Poll;

use tokio::sync::OnceCell;

use super::commands::{self, Invocation};
use super::errors::{self, guard};
use super::{Handler, Incoming};
use crate::i18n::Translations;
use crate::settings::Groups;
use crate::shutdown::Shutdown;
use crate::store::{GroupId, GroupSettings, Store, StoreError, Verification};
use crate::telegram::{Client, Message, User};

/// The version and contact address the bot introduces itself with.
const VERSION: &str = " BRN 'MASTER' 4.0.8 (Noodle Dragon) ";
const CONTACT: &str = "contact@ncanthrosociety.com";

pub type HandlerError = Box<dyn std::error::Error + Send + Sync>;
pub type Task<'a, T> = Pin<Box<dyn Future<Output = Result<T, HandlerError>> + Send + 'a>>;

/// Whether the handlers after this one still get the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Continue,
    Stop,
}

/// What every handler can reach.
#[derive(Clone)]
pub struct Services {
    pub client: Client,
    pub store: Store,
    pub groups: Groups,
}

/// One message being handled.
pub struct Context<'a> {
    pub services: &'a Services,
    pub update_id: i64,
    pub message: &'a Message,
    pub settings: Arc<GroupSettings>,
    /// Set by a join filter that muted the member, so the challenge records it. Each member who
    /// joins starts with it unset.
    pub muted: AtomicBool,
    /// Filled by [`Context::sender_record`].
    record: OnceCell<Option<Verification>>,
}

impl Context<'_> {
    pub fn group(&self) -> GroupId {
        self.message.chat.id
    }

    /// The sender's verification record in this group, read at most once for a message.
    pub async fn sender_record(&self) -> Result<Option<&Verification>, StoreError> {
        let Some(sender) = &self.message.from else {
            return Ok(None);
        };
        let record = self
            .record
            .get_or_try_init(|| {
                self.services
                    .store
                    .latest_verification(sender.id, self.group())
            })
            .await?;
        Ok(record.as_ref())
    }

    /// Deletes the message being handled. A refusal is already logged by the client.
    pub async fn delete(&self) {
        let _ = self
            .services
            .client
            .delete_message(self.group(), self.message.message_id)
            .await;
    }

    /// Sends a plain message that is deleted again after a while.
    pub async fn say_for_a_while(&self, text: &str) {
        let sent = self
            .services
            .client
            .send_message(self.group(), text, None)
            .await;
        if let Ok(sent) = sent {
            crate::cleanup::later(self.services, self.group(), sent.message_id).await;
        }
    }

    /// A text in the group's language.
    pub fn text(&self, key: &str, args: &[&str]) -> String {
        Translations::built_in().text(&self.settings.language, key, args)
    }

    /// Sends a plain message to the group. A refusal is already logged by the client.
    pub async fn say(&self, text: &str) {
        let _ = self
            .services
            .client
            .send_message(self.group(), text, None)
            .await;
    }
}

/// Runs for each member who joins.
pub trait JoinHandler: Send + Sync {
    fn name(&self) -> &'static str;
    fn joined<'a>(&'a self, context: &'a Context<'a>, member: &'a User) -> Task<'a, Flow>;
}

/// Runs for a person's message.
pub trait MessageHandler: Send + Sync {
    fn name(&self) -> &'static str;
    fn message<'a>(&'a self, context: &'a Context<'a>) -> Task<'a, Flow>;
}

/// A command. Only administrators can run one.
pub trait Command: Send + Sync {
    /// With its slash, such as `/xeverify`.
    fn name(&self) -> &'static str;
    fn run<'a>(&'a self, context: &'a Context<'a>, command: &'a Invocation<'a>) -> Task<'a, ()>;
}

/// Whether a verification can be finished now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verified {
    Done,
    /// Leave the record as it is; the next check asks again.
    TryAgainLater,
}

/// Runs when a member who verified is being dealt with, before the record is marked as dealt
/// with. It may run again for the same record, so it must not mind that.
pub trait VerifiedHandler: Send + Sync {
    fn name(&self) -> &'static str;
    fn verified<'a>(
        &'a self,
        services: &'a Services,
        record: &'a Verification,
        settings: &'a GroupSettings,
    ) -> Task<'a, Verified>;
}

/// Work that goes on beside polling, until a stop is requested.
pub trait Job: Send + Sync {
    fn run<'a>(
        &'a self,
        services: &'a Services,
        verified: &'a [Box<dyn VerifiedHandler>],
        shutdown: &'a Shutdown,
    ) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>>;
}

/// What the later modules add, in the order added.
#[derive(Default)]
pub struct Hooks {
    joins: Vec<Box<dyn JoinHandler>>,
    messages: Vec<Box<dyn MessageHandler>>,
    raw: Vec<Box<dyn MessageHandler>>,
    commands: BTreeMap<&'static str, Box<dyn Command>>,
    verified: Vec<Box<dyn VerifiedHandler>>,
    jobs: Vec<Box<dyn Job>>,
}

impl Hooks {
    pub fn on_join(&mut self, handler: impl JoinHandler + 'static) {
        self.joins.push(Box::new(handler));
    }

    /// For messages with text, after any command in them.
    pub fn on_message(&mut self, handler: impl MessageHandler + 'static) {
        self.messages.push(Box::new(handler));
    }

    /// For every message of a person, last.
    pub fn on_any_message(&mut self, handler: impl MessageHandler + 'static) {
        self.raw.push(Box::new(handler));
    }

    pub fn on_verified(&mut self, handler: impl VerifiedHandler + 'static) {
        self.verified.push(Box::new(handler));
    }

    pub fn job(&mut self, job: impl Job + 'static) {
        self.jobs.push(Box::new(job));
    }

    pub fn command(&mut self, command: impl Command + 'static) {
        self.commands.insert(command.name(), Box::new(command));
    }
}

pub struct Router {
    hooks: Hooks,
    services: Services,
    me: User,
}

impl Router {
    pub fn new(hooks: Hooks, services: Services, me: User) -> Self {
        Self {
            hooks,
            services,
            me,
        }
    }

    async fn new_members(&self, context: &Context<'_>, members: &[User]) {
        for member in members {
            // What the filters note about one member does not carry over to the next.
            let context = &Context {
                services: context.services,
                update_id: context.update_id,
                message: context.message,
                settings: context.settings.clone(),
                muted: AtomicBool::new(false),
                record: OnceCell::new(),
            };
            if member.id == self.me.id {
                self.introduce(context).await;
            }
            // Bots are not challenged.
            if member.is_bot {
                continue;
            }
            // One line in the chat for a member, however many handlers fail for them.
            let mut told = false;
            for handler in &self.hooks.joins {
                match guard(|| handler.joined(context, member)).await {
                    Ok(Flow::Continue) => {}
                    Ok(Flow::Stop) => break,
                    // The others still run, so the member is still challenged.
                    Err(failure) => {
                        let tag = errors::report(context.group(), handler.name(), failure);
                        if !told {
                            apologise(context, &tag).await;
                            told = true;
                        }
                    }
                }
            }
        }
    }

    /// Said when the bot is added to a group; in English, as the group has chosen nothing yet.
    async fn introduce(&self, context: &Context<'_>) {
        let translations = Translations::built_in();
        let english = translations.language("en");
        let name = translations.text("en", "locale/currentLangName", &[]);
        let about = translations.text(
            "en",
            "basic/xenfbot",
            &[VERSION, &name, &english.authors, &english.version, CONTACT],
        );
        let welcome = translations.text("en", "basic/welcome", &[]);
        context.say(&format!("{about}\n\n{welcome}")).await;
    }

    async fn command(&self, context: &Context<'_>) {
        let Some(text) = &context.message.text else {
            return;
        };
        let username = self.me.username.as_deref().unwrap_or_default();
        let Some(invocation) = commands::read(text, username) else {
            return;
        };
        let Some(command) = self.hooks.commands.get(invocation.name) else {
            return;
        };
        match self.is_admin(context).await {
            Some(true) => {
                if let Err(failure) = guard(|| command.run(context, &invocation)).await {
                    let tag = errors::report(context.group(), command.name(), failure);
                    apologise(context, &tag).await;
                }
            }
            Some(false) => {
                context
                    .say(&context.text("basic/commands/noPermission", &[]))
                    .await;
            }
            None => {}
        }
    }

    /// `None` if Telegram cannot say, in which case nothing is run.
    async fn is_admin(&self, context: &Context<'_>) -> Option<bool> {
        if context.message.is_from_anonymous_admin() {
            return Some(true);
        }
        let sender = context.message.from.as_ref()?;
        match self
            .services
            .client
            .get_chat_member(context.group(), sender.id)
            .await
        {
            Ok(member) => Some(member.is_admin()),
            Err(error) => {
                tracing::warn!(group = %context.group(), %error, "cannot tell whether the sender is an admin");
                None
            }
        }
    }

    async fn run_message_handlers(
        &self,
        context: &Context<'_>,
        handlers: &[Box<dyn MessageHandler>],
    ) {
        for handler in handlers {
            match guard(|| handler.message(context)).await {
                Ok(Flow::Continue) => {}
                Ok(Flow::Stop) => break,
                // Logged only: replying to every failing message would flood the chat.
                Err(failure) => {
                    errors::report(context.group(), handler.name(), failure);
                }
            }
        }
    }
}

/// The short line the chat gets: the tag, and nothing about what went wrong.
async fn apologise(context: &Context<'_>, tag: &str) {
    context
        .say(&context.text("basic/commands/commandError", &[tag]))
        .await;
}

impl Handler for Router {
    async fn background(&self, shutdown: &Shutdown) {
        let mut jobs: Vec<_> = self
            .hooks
            .jobs
            .iter()
            .map(|job| job.run(&self.services, &self.hooks.verified, shutdown))
            .collect();
        // Done when every job is.
        poll_fn(|context| {
            jobs.retain_mut(|job| job.as_mut().poll(context).is_pending());
            if jobs.is_empty() {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await;
    }

    async fn handle(&self, incoming: Incoming) {
        let message = &incoming.message;
        let context = Context {
            services: &self.services,
            update_id: incoming.update_id,
            message,
            settings: incoming.settings.clone(),
            muted: AtomicBool::new(false),
            record: OnceCell::new(),
        };
        let anonymous_admin = message.is_from_anonymous_admin();
        let person = !anonymous_admin && message.from.as_ref().is_some_and(|from| !from.is_bot);

        // Whoever added them, members who join are handled.
        if let Some(members) = &message.new_chat_members {
            self.new_members(&context, members).await;
        }
        if person || anonymous_admin {
            self.command(&context).await;
        }
        if person {
            if message.text.is_some() {
                self.run_message_handlers(&context, &self.hooks.messages)
                    .await;
            }
            self.run_message_handlers(&context, &self.hooks.raw).await;
        }
    }
}
