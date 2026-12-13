//! runner loopから呼ぶapplication lifecycleの共通処理。

use std::{cell::RefCell, collections::VecDeque, rc::Rc, time::Duration};

use ratatui::{Frame, layout::Rect};

use crate::{
    components::{AppComponent, RequestSink},
    platform::host::HostEvent,
    platform::runtime::{BackgroundCompletion, BackgroundSpawner},
    stores::{Action, Dispatcher},
    usecases::{UsecaseEvent, UsecaseOutput, UsecaseRequest},
};

/// `now`が`last`より前、または`chrono::Duration`の範囲外ならゼロを返す。
pub(crate) fn tick_since(last: Duration, now: Duration) -> chrono::Duration {
    chrono::Duration::from_std(now.saturating_sub(last))
        .unwrap_or_else(|_| chrono::Duration::zero())
}

pub(crate) fn handle_host_event(
    event: HostEvent,
    app_component: &mut AppComponent,
    dispatcher: Rc<RefCell<Dispatcher>>,
    sink: &mut RequestSink,
) -> bool {
    match event {
        HostEvent::Input(event) => app_component.handle_key_event(event, dispatcher, sink),
        HostEvent::Ignored => true,
    }
}

/// 受理したcompletionのActionをdispatchし、後続要求を`requests`、イベントを`events`の末尾に積む。
pub(crate) fn move_worker_action<S: BackgroundSpawner<Output = UsecaseOutput>>(
    spawner: &S,
    dispatcher: Rc<RefCell<Dispatcher>>,
    requests: &mut VecDeque<UsecaseRequest>,
    events: &mut Vec<UsecaseEvent>,
) -> Option<String> {
    let mut worker_panic_message = None;
    while let Some(completion) = spawner.try_recv_completion() {
        match completion {
            BackgroundCompletion::Succeeded(output) => {
                // completionの受理順とtaskが生成したActionの順序を保ってmain thread上でdispatchする。
                for action in output.actions {
                    dispatcher.borrow_mut().dispatch(action);
                }
                requests.extend(output.requests);
                events.extend(output.events);
            }
            BackgroundCompletion::Panicked { message } => {
                // Storeへ通常のActionとして流さず、runnerへ返してプロセスの異常終了を判断させる。
                worker_panic_message = Some(message);
            }
        }
    }
    worker_panic_message
}

pub(crate) fn consume_editor_worker_actions<S: BackgroundSpawner<Output = UsecaseOutput>>(
    spawner: &S,
    dispatcher: Rc<RefCell<Dispatcher>>,
    requests: &mut VecDeque<UsecaseRequest>,
    events: &mut Vec<UsecaseEvent>,
) -> Option<String> {
    let worker_panic_message = move_worker_action(spawner, dispatcher.clone(), requests, events);
    while dispatcher.borrow().pending_action_count() > 0 {
        dispatcher.borrow_mut().consume_action();
    }
    worker_panic_message
}

pub(crate) fn update(
    dispatcher: Rc<RefCell<Dispatcher>>,
    app_component: &mut AppComponent,
    area: Rect,
) {
    while dispatcher.borrow().pending_action_count() > 0 {
        dispatcher.borrow_mut().consume_action();
        app_component.update(dispatcher.clone(), dispatcher.borrow().store(), area);
    }
}

/// `events`を受理順に`AppComponent`へ渡し、イベントで変わったComponentへStoreを反映する。
pub(crate) fn deliver_usecase_events(
    events: &mut Vec<UsecaseEvent>,
    app_component: &mut AppComponent,
    dispatcher: Rc<RefCell<Dispatcher>>,
    area: Rect,
) {
    if events.is_empty() {
        return;
    }
    app_component.handle_usecase_events(std::mem::take(events), dispatcher.borrow().store());
    app_component.update(dispatcher.clone(), dispatcher.borrow().store(), area);
}

pub(crate) fn draw(
    frame: &mut Frame,
    app_component: &AppComponent,
    dispatcher: Rc<RefCell<Dispatcher>>,
) {
    app_component.render(dispatcher.borrow().store(), frame, frame.area());
}

pub(crate) fn consume_initial_actions(dispatcher: Rc<RefCell<Dispatcher>>, actions: Vec<Action>) {
    let mut d = dispatcher.borrow_mut();
    for action in actions {
        d.dispatch(action);
    }
    while d.pending_action_count() > 0 {
        d.consume_action();
    }
}
