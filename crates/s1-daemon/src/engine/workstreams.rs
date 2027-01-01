use std::sync::Arc;

use s1_protocol::attachment::AttachmentRejection;
use s1_protocol::ids::{ClientMsgId, ThreadId};
use s1_protocol::model::{ThreadSummary, now_ms};
use s1_protocol::workstream::folder::{
    BriefWriteParams, FileAddParams, FileEdit, FileEditParams, MemoryEdit, MemoryEditParams,
    MemoryFileParams, MemoryText, WorkstreamContents, note, topic_name,
};
use s1_protocol::workstream::{
    WorkstreamChange, WorkstreamChatParams, WorkstreamRefusal, WorkstreamUpdateParams, goal,
};
use s1_protocol::{ErrorCode, RpcError};

use super::Engine;
use crate::store::{BranchName, ChangeKind, ThreadInitialization, Writer};
use crate::workstream::folder::{Book, Contents, Folder, contents, refused};

impl Engine {
    pub(crate) fn update_workstream(
        &self,
        params: &WorkstreamUpdateParams,
        writer: Writer<'_>,
    ) -> Result<ThreadSummary, RpcError> {
        if let WorkstreamChange::Goal(text) = &params.change {
            goal(text).map_err(refused)?;
        }
        if !params.change.is_valid() {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("reason", "workstream"));
        }
        if let Some(model) = params.change.model()
            && !self.known_agent(&model.agent_id)
        {
            return Err(
                RpcError::new(ErrorCode::AgentNotFound).with("agent_id", model.agent_id.clone())
            );
        }
        let thread = self
            .store()
            .change_workstream(&params.thread_id, &params.change, writer)?;
        self.hub().thread_upserted(&thread);
        self.notices().slots_changed(&thread.thread_id);
        self.workstream_alarm.notify_one();
        Ok(thread)
    }

    pub(crate) fn workstream_contents(
        &self,
        id: &ThreadId,
    ) -> Result<WorkstreamContents, RpcError> {
        contents(self, id)
    }

    fn user_book<'a>(&'a self, project: &'a ThreadId) -> Book<'a> {
        Book {
            engine: self,
            project,
            writer: Writer::USER,
        }
    }

    pub(crate) fn write_workstream_brief(
        &self,
        params: &BriefWriteParams,
    ) -> Result<WorkstreamContents, RpcError> {
        self.user_book(&params.thread_id)
            .write_brief(&params.text)?;
        contents(self, &params.thread_id)
    }

    pub(crate) fn read_workstream_memory(
        &self,
        params: &MemoryFileParams,
    ) -> Result<MemoryText, RpcError> {
        let name =
            topic_name(&params.name).ok_or_else(|| refused(WorkstreamRefusal::MemoryTopic))?;
        let text = Folder::of(&self.home(), &params.thread_id)
            .memory_text(&name)
            .map_err(RpcError::internal)?;
        Ok(MemoryText { text })
    }

    pub(crate) fn edit_workstream_memory(
        &self,
        params: &MemoryEditParams,
    ) -> Result<WorkstreamContents, RpcError> {
        let book = self.user_book(&params.thread_id);
        match &params.edit {
            MemoryEdit::Remember { text } => {
                let text = note(text).ok_or_else(|| refused(WorkstreamRefusal::MemoryText))?;
                book.remember(&text, None)?;
            }
            MemoryEdit::Correct { old, text } => {
                let text = note(text).ok_or_else(|| refused(WorkstreamRefusal::MemoryText))?;
                book.restate(old, Some(&text), ChangeKind::Memory)?;
            }
            MemoryEdit::Forget { text } => book.restate(text, None, ChangeKind::Forgotten)?,
            MemoryEdit::Write { name, before, text } => book.rewrite(name, before, text)?,
            MemoryEdit::Remove { name } => book.remove_topic(name)?,
            MemoryEdit::Undo { id } => book.undo(*id)?,
        }
        contents(self, &params.thread_id)
    }

    pub(crate) fn edit_workstream_file(
        &self,
        params: &FileEditParams,
    ) -> Result<WorkstreamContents, RpcError> {
        let book = self.user_book(&params.thread_id);
        match &params.edit {
            FileEdit::Folder { path } => book.make_folder(path)?,
            FileEdit::Move { path, to } => {
                book.move_file(path, to)?;
            }
            FileEdit::Pin { path, pinned } => book.pin(path, *pinned)?,
            FileEdit::Remove { path } => book.remove_file(path)?,
        }
        contents(self, &params.thread_id)
    }

    pub(crate) async fn add_workstream_file(
        self: &Arc<Self>,
        params: FileAddParams,
    ) -> Result<WorkstreamContents, RpcError> {
        let session = self.caller()?.session;
        let engine = self.clone();
        super::blocking(move || {
            let attachment = &params.attachment;
            let unavailable = || super::rejected_attachment(AttachmentRejection::Unavailable);
            if !crate::attachments::is_pending(&attachment.id)
                || !engine
                    .store()
                    .may_claim(&attachment.id, session.as_deref())?
            {
                return Err(unavailable());
            }
            let uploads = engine.mcp().attachments.dir();
            let path =
                crate::attachments::path_by_id(&uploads, &attachment.id).ok_or_else(unavailable)?;
            let book = engine.user_book(&params.thread_id);
            let wanted = match params.folder.as_deref() {
                Some(folder) => format!("{folder}/{}", attachment.name.replace(['/', '\\'], "-")),
                None => attachment.name.replace(['/', '\\'], "-"),
            };
            let name = book
                .folder()
                .free_name(&wanted)
                .ok_or_else(|| refused(WorkstreamRefusal::FileName))?;
            book.save_file(&name, &Contents::Copy(&path))?;
            crate::attachments::discard_pending(&uploads, &attachment.id);
            contents(&engine, &params.thread_id)
        })
        .await?
    }

    pub(crate) async fn open_workstream_chat(
        self: &Arc<Self>,
        params: WorkstreamChatParams,
    ) -> Result<ThreadSummary, RpcError> {
        let command = &params.command_id;
        let _guard = self.reserve_request(&format!("launch/{command}")).await;
        let (digest, session) = self.command_digest(command, &(&params.thread_id, &params.text))?;
        if params.text.trim().is_empty() {
            return Err(RpcError::new(ErrorCode::InvalidParams).with("reason", "text"));
        }
        let receipt = crate::store::Launch {
            command,
            digest,
            session: session.as_deref(),
            initial: Some(&params.text),
        };
        if let Some(thread) = self.store().launched(receipt)? {
            return Ok(thread);
        }
        let project = self.store().thread(&params.thread_id)?;
        if project.workstream.is_none() {
            return Err(RpcError::not_found("workstream", &params.thread_id));
        }
        let new = crate::workstream::chat_in(self, &project, "");
        let checkout = crate::mcp::tools::tasks::child_worktree_strategy(self, &project).await;
        let thread = match checkout {
            Ok(strategy) => {
                self.provision_with_receipt(new, strategy, None, Some(receipt))?
                    .0
            }
            Err(_) => {
                let start = ThreadInitialization {
                    launch: Some(receipt),
                    ..Default::default()
                };
                let thread = self.store().create_thread_at(
                    new,
                    now_ms(),
                    None,
                    None,
                    BranchName::Final,
                    start,
                )?;
                self.hub().thread_upserted(&thread);
                self.wake(&thread.thread_id);
                thread
            }
        };
        self.start_initial_title(
            &thread.thread_id,
            &ClientMsgId::initial(&thread.thread_id),
            &thread.title,
            &params.text,
            &[],
        );
        Ok(thread)
    }
}
