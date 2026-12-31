//! 파일 썸네일. 시스템의 Quick Look 썸네일 생성기에 맡긴다.
//! 생성은 시스템의 별도 프로세스에서 비동기로 이뤄지고, 이 앱은 줄인 결과 그림만 받는다. 디스크에 따로 저장하지 않는다.

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_app_kit::NSImage;
use objc2_foundation::{NSError, NSSize, NSString, NSURL};
use objc2_quick_look_thumbnailing::{
    QLThumbnailGenerationRequest, QLThumbnailGenerationRequestRepresentationTypes, QLThumbnailGenerator,
    QLThumbnailRepresentation,
};

/// 진행 중인 요청. 필요 없어지면 취소한다.
pub struct Request(Retained<QLThumbnailGenerationRequest>);

impl Request {
    pub fn cancel(&self) {
        unsafe { QLThumbnailGenerator::sharedGenerator().cancelRequest(&self.0) };
    }
}

/// 완료 핸들러(백그라운드 스레드)에서 메인 스레드로 그림을 넘기는 상자.
struct Ready(Option<Retained<NSImage>>);
// NSImage는 만든 뒤 다른 스레드로 넘겨 쓰는 것이 허용된다. 여기서는 만들자마자 메인 스레드로 넘기고 그쪽에서만 쓴다.
unsafe impl Send for Ready {}

impl Ready {
    fn take(self) -> Option<Retained<NSImage>> {
        self.0
    }
}

/// `path`의 썸네일을 `size`(pt) 안에 들어가게 요청한다. 끝나면 메인 스레드에서 `done(경로, 그림)`을 부른다.
/// 썸네일을 만들 수 없는 파일이면 그림은 None이다.
pub fn request(path: &str, size: NSSize, scale: f64, done: fn(String, Option<Retained<NSImage>>)) -> Request {
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    let request = unsafe {
        QLThumbnailGenerationRequest::initWithFileAtURL_size_scale_representationTypes(
            QLThumbnailGenerationRequest::alloc(),
            &url,
            size,
            scale,
            QLThumbnailGenerationRequestRepresentationTypes::Thumbnail,
        )
    };
    let owned = path.to_string();
    let handler = RcBlock::new(move |rep: *mut QLThumbnailRepresentation, error: *mut NSError| {
        if std::env::var_os("RECENTIFY_TRACE").is_some() {
            let why = unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string());
            eprintln!("thumbnail rep={} error={why:?}", !rep.is_null());
        }
        let ready = Ready(unsafe { rep.as_ref() }.map(|r| unsafe { r.NSImage() }));
        let path = owned.clone();
        DispatchQueue::main().exec_async(move || done(path, ready.take()));
    });
    unsafe {
        QLThumbnailGenerator::sharedGenerator()
            .generateBestRepresentationForRequest_completionHandler(&request, &handler)
    };
    Request(request)
}
