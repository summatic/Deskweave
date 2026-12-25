//! Shows macOS notifications. A click on one opens the item it is about.

use crate::space::Space;

pub struct Notice {
    pub space: Space,
    pub id: String,
    pub title: String,
    pub body: String,
    pub sound: bool,
}

#[cfg(target_os = "macos")]
pub use macos::{remove, show, start};

/// Other systems are only used to test the rest of the app.
#[cfg(not(target_os = "macos"))]
pub use elsewhere::{remove, show, start};

#[cfg(not(target_os = "macos"))]
mod elsewhere {
    use super::{Notice, Space};

    pub fn start(_on_click: impl Fn(Space, String) + Send + Sync + 'static) {}

    pub fn show(notice: &Notice) {
        let Notice {
            space,
            id,
            title,
            body,
            sound,
        } = notice;
        eprintln!(
            "notification {}|{id}: {title} / {body} (sound: {sound})",
            space.id()
        );
    }

    pub fn remove(_space: Space, _ids: &[String]) {}
}

#[cfg(target_os = "macos")]
mod macos {
    use std::sync::OnceLock;

    use block2::{DynBlock, RcBlock};
    use objc2::rc::Retained;
    use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, AnyThread};
    use objc2_foundation::{NSArray, NSBundle, NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
        UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
        UNNotificationSound, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };

    use super::{Notice, Space};

    type OnClick = Box<dyn Fn(Space, String) + Send + Sync>;
    static ON_CLICK: OnceLock<OnClick> = OnceLock::new();

    define_class!(
        // SAFETY: NSObject has no subclassing requirements, and the class does not implement Drop.
        #[unsafe(super(NSObject))]
        #[name = "DeskweaveNotificationDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            /// macOS shows nothing for the app in front unless told to, but the user may be in the
            /// other window.
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present(
                &self,
                _center: &UNUserNotificationCenter,
                _notification: &UNNotification,
                done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
            ) {
                done.call((UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List
                    | UNNotificationPresentationOptions::Sound,));
            }

            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(
                &self,
                _center: &UNUserNotificationCenter,
                response: &UNNotificationResponse,
                done: &DynBlock<dyn Fn()>,
            ) {
                let key = response.notification().request().identifier().to_string();
                if let (Some((space, id)), Some(on_click)) = (key.split_once('|'), ON_CLICK.get()) {
                    if let Some(space) = Space::from_label(space) {
                        on_click(space, id.to_string());
                    }
                }
                done.call(());
            }
        }
    );

    impl Delegate {
        fn new() -> Retained<Self> {
            // SAFETY: NSObject's init takes no arguments and always succeeds.
            unsafe { msg_send![Self::alloc(), init] }
        }
    }

    /// Asking for the center outside an app bundle, as in `tauri dev`, ends the process.
    fn center() -> Option<Retained<UNUserNotificationCenter>> {
        let is_app = NSBundle::mainBundle()
            .bundlePath()
            .to_string()
            .ends_with(".app");
        is_app.then(UNUserNotificationCenter::currentNotificationCenter)
    }

    /// Asks for permission the first time. Has to run before the app finishes starting, or a click
    /// that starts the app is lost.
    pub fn start(on_click: impl Fn(Space, String) + Send + Sync + 'static) {
        let Some(center) = center() else { return };
        let _ = ON_CLICK.set(Box::new(on_click));
        let delegate = Delegate::new();
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        // The center does not keep its delegate, and this one is needed until the app ends.
        std::mem::forget(delegate);
        let answered = RcBlock::new(|allowed: Bool, error: *mut NSError| {
            eprintln!("notifications allowed: {}", allowed.as_bool());
            log(error);
        });
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &answered,
        );
    }

    pub fn show(notice: &Notice) {
        let Some(center) = center() else { return };
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&notice.title));
        content.setBody(&NSString::from_str(&notice.body));
        if notice.sound {
            content.setSound(Some(&UNNotificationSound::defaultSound()));
        }
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&key(notice.space, &notice.id)),
            &content,
            None,
        );
        let added = RcBlock::new(log);
        center.addNotificationRequest_withCompletionHandler(&request, Some(&added));
    }

    /// Takes back notifications about what is over.
    pub fn remove(space: Space, ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        let Some(center) = center() else { return };
        let keys: Vec<_> = ids
            .iter()
            .map(|id| NSString::from_str(&key(space, id)))
            .collect();
        center.removeDeliveredNotificationsWithIdentifiers(&NSArray::from_retained_slice(&keys));
    }

    fn key(space: Space, id: &str) -> String {
        format!("{}|{id}", space.id())
    }

    fn log(error: *mut NSError) {
        // SAFETY: macOS passes null or an error that lives until the handler returns.
        if let Some(error) = unsafe { error.as_ref() } {
            eprintln!("notification failed: {}", error.localizedDescription());
        }
    }
}
