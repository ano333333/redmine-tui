//! Componentが要求した外部副作用をnative/Web共通runnerから起動する。

use std::{cell::RefCell, collections::VecDeque, io, rc::Rc};

use ratatui::layout::Rect;

use crate::{
    clients::{local_file::LocalFileClient, redmine::RedmineClient},
    components::{AppComponent, RequestSink},
    platform::{
        editor::{EditorRequest, TextEditor},
        host::{HostEvent, PlatformHost},
        runtime::{BackgroundSpawner, LocalTask},
    },
    stores::Dispatcher,
    usecases::{UsecaseClients, UsecaseOutput, UsecaseRequest, start_usecase},
};

use super::lifecycle::{handle_host_event, update};

type EditorSession<'a> = LocalTask<'a, io::Result<String>>;

pub(crate) struct UsecaseQueue<'s, S, C, F> {
    pub(super) requests: VecDeque<UsecaseRequest>,
    pub(super) spawner: &'s S,
    pub(super) clients: UsecaseClients<C, F>,
}

impl<'s, S, C, F> UsecaseQueue<'s, S, C, F>
where
    S: BackgroundSpawner<Output = UsecaseOutput>,
    C: RedmineClient + Send + Sync + 'static,
    F: LocalFileClient + Send + Sync + 'static,
{
    pub(crate) fn new(spawner: &'s S, clients: UsecaseClients<C, F>) -> Self {
        Self {
            requests: VecDeque::new(),
            spawner,
            clients,
        }
    }

    /// `requests`を先頭から1件ずつ起動し、起動するたびにupdateする。
    ///
    /// 次の要求を起動する時点で前の要求の起動Actionを消費済みにするため、同じIssueへの
    /// `FetchIssue`が続いても、2件目は1件目の取得開始を観測して起動しない。
    pub(crate) fn drain(
        &mut self,
        app_component: &mut AppComponent,
        dispatcher: Rc<RefCell<Dispatcher>>,
        area: Rect,
    ) {
        while let Some(request) = self.requests.pop_front() {
            if let Some(task) = start_usecase(request, dispatcher.clone(), self.clients.clone()) {
                self.spawner.spawn(task);
            }
            update(dispatcher.clone(), app_component, area);
        }
    }
}

pub(crate) struct EditorSlot<'a, E> {
    editor: &'a E,
    pub(super) session: Option<EditorSession<'a>>,
}

impl<'a, E: TextEditor> EditorSlot<'a, E> {
    pub(crate) fn new(editor: &'a E) -> Self {
        Self {
            editor,
            session: None,
        }
    }

    fn open<H: PlatformHost>(
        &mut self,
        request: EditorRequest,
        app_component: &mut AppComponent,
        host: &mut H,
    ) {
        // FIXME: 実terminalとexternal editor processを使い、editorの成否にかかわらず長時間滞在後もtoastが残ることをE2E testで確認する。
        // FIXME: 実terminalとexternal editor processを使い、editor失敗時のtoast追加とfocus/cursor維持をE2E testで確認する。
        // FIXME: 実terminalとexternal editor processを使い、アプリ終了時にterminal状態が復元されeditor processがkillされることをE2E testで確認する。
        if let Err(error) = host.suspend_for_editor() {
            handle_editor_failure(app_component, &error, "failed to leave terminal for editor");
        } else {
            self.session = Some(LocalTask::new(self.editor.edit(request)));
        }
    }
}

/// Componentが`sink`に書いた要求を処理する。Usecaseの要求をすべて起動した後にeditorを起動する。
pub(crate) fn handle_component_requests<S, C, F, E, H>(
    sink: &mut RequestSink,
    usecases: &mut UsecaseQueue<'_, S, C, F>,
    editor: &mut EditorSlot<'_, E>,
    app_component: &mut AppComponent,
    dispatcher: Rc<RefCell<Dispatcher>>,
    host: &mut H,
) where
    S: BackgroundSpawner<Output = UsecaseOutput>,
    C: RedmineClient + Send + Sync + 'static,
    F: LocalFileClient + Send + Sync + 'static,
    E: TextEditor,
    H: PlatformHost,
{
    usecases.requests.extend(sink.take_usecases());
    usecases.drain(app_component, dispatcher, host.area());
    if let Some(request) = sink.take_editor() {
        editor.open(request, app_component, host);
    }
}

/// 入力をComponentへ渡し、発行された要求を起動してからComponentを更新する。
///
/// Usecaseが起動時にdispatchするActionを、この入力の後のupdateで反映済みにするため、
/// updateより先に要求を起動する。アプリを続ける場合にtrueを返す。
pub(crate) fn handle_input<S, C, F, E, H>(
    event: HostEvent,
    sink: &mut RequestSink,
    usecases: &mut UsecaseQueue<'_, S, C, F>,
    editor: &mut EditorSlot<'_, E>,
    app_component: &mut AppComponent,
    dispatcher: Rc<RefCell<Dispatcher>>,
    host: &mut H,
) -> bool
where
    S: BackgroundSpawner<Output = UsecaseOutput>,
    C: RedmineClient + Send + Sync + 'static,
    F: LocalFileClient + Send + Sync + 'static,
    E: TextEditor,
    H: PlatformHost,
{
    let should_continue = handle_host_event(event, app_component, dispatcher.clone(), sink);
    handle_component_requests(
        sink,
        usecases,
        editor,
        app_component,
        dispatcher.clone(),
        host,
    );
    if should_continue {
        let area = host.area();
        update(dispatcher.clone(), app_component, area);
        app_component.update(dispatcher.clone(), dispatcher.borrow().store(), area);
    }
    should_continue
}

pub(crate) fn handle_editor_failure(
    app_component: &mut AppComponent,
    error: &dyn std::fmt::Display,
    message: &'static str,
) {
    tracing::event!(target: module_path!(), tracing::Level::ERROR, error = %error, "{message}");
    app_component.handle_editor_completion(Err(error));
}
