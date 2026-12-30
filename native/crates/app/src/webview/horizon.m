// Horizon's network pages are native siblings of the chrome's document,
// never frames in its origin. A guest gets no JDE handlers or URL schemes.
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <QuartzCore/QuartzCore.h>
#import <CommonCrypto/CommonDigest.h>
#import <objc/runtime.h>

static BOOL webURL(NSURL *url) {
    NSString *scheme = url.scheme.lowercaseString;
    return ([scheme isEqual:@"https"] || [scheme isEqual:@"http"]) &&
           url.host.length && !url.user && !url.password && [url.absoluteString lengthOfBytesUsingEncoding:NSUTF8StringEncoding] <= 4096;
}

static WKWebsiteDataStore *storeForScope(NSString *scope) {
    if (@available(macOS 14.0, *)) {
        if (![scope hasPrefix:@"temporary:"]) {
            NSData *bytes = [scope dataUsingEncoding:NSUTF8StringEncoding];
            unsigned char digest[CC_SHA256_DIGEST_LENGTH];
            CC_SHA256(bytes.bytes, (CC_LONG)bytes.length, digest);
            digest[6] = (digest[6] & 0x0f) | 0x80;
            digest[8] = (digest[8] & 0x3f) | 0x80;
            NSUUID *key = [[NSUUID alloc] initWithUUIDBytes:digest];
            return [WKWebsiteDataStore dataStoreForIdentifier:key];
        }
    }
    // Old WebKit has no named stores. Never fall back to the app's default jar.
    return WKWebsiteDataStore.nonPersistentDataStore;
}

@class JDEBrowserTab;
@interface JDEBrowser : NSObject
@property(weak) WKWebView *host;
@property(copy) NSString *scope, *active, *probe, *consoleScript;
@property(strong) WKWebsiteDataStore *store;
@property(strong) NSMutableDictionary<NSString *,JDEBrowserTab *> *tabs;
@property(strong) id monitor;
- (void)close;
- (void)command:(NSDictionary *)command;
- (void)emit:(NSString *)name tab:(NSString *)tab info:(NSDictionary *)info;
@end

@interface JDEBrowserTab : NSObject <WKNavigationDelegate, WKUIDelegate, WKScriptMessageHandler, WKDownloadDelegate>
@property(weak) JDEBrowser *browser;
@property(copy) NSString *key;
@property(strong) WKWebView *desktop, *phone;
@property(strong) NSMapTable<WKDownload *,NSString *> *downloads;
@property BOOL queued, disposed, skipMirror;
@property NSUInteger samples;
@property NSTimeInterval lastSample;
- (void)close;
@end

static WKContentWorld *inspectorWorld(void) {
    return [WKContentWorld worldWithName:@"jde.horizon.inspector"];
}

static void inspect(WKWebView *view, NSDictionary *command) {
    [view callAsyncJavaScript:@"window.__jdeHorizonProbe?.(command)"
                    arguments:@{@"command":command} inFrame:nil
               inContentWorld:inspectorWorld() completionHandler:nil];
}

static void retire(WKWebView *view) {
    if (!view) return;
    view.navigationDelegate = nil;
    view.UIDelegate = nil;
    [view.configuration.userContentController removeScriptMessageHandlerForName:@"horizonProbe"
                                                                  contentWorld:inspectorWorld()];
    [view stopLoading];
    [view.superview removeFromSuperview];
    [view removeFromSuperview];
}

// The wrapper scales logical CSS pixels, maintaining media query breakpoints
// even when the macOS window is too small for both devices at full size.
static void place(WKWebView *view, NSDictionary *rect, NSDictionary *layout) {
    NSView *box = view.superview;
    NSView *host = box.superview;
    CGFloat sx = host.bounds.size.width / MAX(1, [layout[@"width"] doubleValue]);
    CGFloat sy = host.bounds.size.height / MAX(1, [layout[@"height"] doubleValue]);
    CGFloat scale = MAX(0.01, MIN(4, [rect[@"scale"] doubleValue]));
    CGFloat w = [rect[@"w"] doubleValue], h = [rect[@"h"] doubleValue];
    CGFloat x = [rect[@"x"] doubleValue] * sx, y = [rect[@"y"] doubleValue] * sy;
    if (!host.isFlipped) y = host.bounds.size.height - y - h * sy;
    NSRect frame = NSIntersectionRect(NSMakeRect(x,y,w*sx,h*sy),host.bounds);
    if (NSIsEmptyRect(frame) || w/scale > 16384 || h/scale > 16384) {
        box.hidden = YES;
        return;
    }
    box.frame = frame;
    box.bounds = NSMakeRect(0,0,round(w/scale),round(h/scale));
    view.frame = box.bounds;
    box.hidden = NO;
}

@implementation JDEBrowserTab
- (WKWebView *)makeView {
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    config.websiteDataStore = self.browser.store;
    config.preferences.javaScriptCanOpenWindowsAutomatically = NO;
    WKUserContentController *scripts = config.userContentController;
    [scripts addScriptMessageHandler:self contentWorld:inspectorWorld() name:@"horizonProbe"];
    [scripts addUserScript:[[WKUserScript alloc] initWithSource:self.browser.probe
        injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:YES inContentWorld:inspectorWorld()]];
    [scripts addUserScript:[[WKUserScript alloc] initWithSource:self.browser.consoleScript
        injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:YES inContentWorld:WKContentWorld.pageWorld]];
    WKWebView *view = [[WKWebView alloc] initWithFrame:NSMakeRect(0,0,800,600) configuration:config];
    view.navigationDelegate = self;
    view.UIDelegate = self;
    view.allowsBackForwardNavigationGestures = YES;
    NSView *box = [[NSView alloc] initWithFrame:view.frame];
    box.wantsLayer = YES;
    box.layer.masksToBounds = YES;
    box.hidden = YES;
    [self.browser.host addSubview:box positioned:NSWindowAbove relativeTo:nil];
    [box addSubview:view];
    return view;
}

static NSArray *observedKeys(void) {
    return @[@"URL",@"title",@"loading",@"canGoBack",@"canGoForward",@"estimatedProgress"];
}

- (instancetype)initFor:(JDEBrowser *)browser key:(NSString *)key {
    if (!(self = [super init])) return nil;
    _browser = browser;
    _key = [key copy];
    _desktop = [self makeView];
    _downloads = NSMapTable.strongToStrongObjectsMapTable;
    for (NSString *path in observedKeys())
        [_desktop addObserver:self forKeyPath:path options:0 context:NULL];
    return self;
}

- (void)close {
    if (_disposed) return;
    _disposed = YES;
    for (NSString *path in observedKeys()) [_desktop removeObserver:self forKeyPath:path];
    for (WKDownload *download in _downloads.keyEnumerator.allObjects) {
        download.delegate = nil;
        [download cancel:nil];
    }
    [_downloads removeAllObjects];
    retire(_phone);
    retire(_desktop);
    _desktop = _phone = nil;
}

- (void)emit:(NSString *)name info:(NSDictionary *)info {
    if (!_disposed) [_browser emit:name tab:_key info:info];
}

- (void)publish {
    if (_queued || _disposed) return;
    _queued = YES;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 16 * NSEC_PER_MSEC),dispatch_get_main_queue(),^{
        self.queued = NO;
        WKWebView *v = self.desktop;
        if (!v || !webURL(v.URL)) return;
        NSString *title = v.title ?: @"";
        if (title.length > 500) title = [title substringToIndex:NSMaxRange([title rangeOfComposedCharacterSequenceAtIndex:499])];
        [self emit:@"navigation" info:@{@"url":v.URL.absoluteString,@"title":title,@"loading":@(v.loading),
            @"back":@(v.canGoBack),@"forward":@(v.canGoForward),@"progress":@(v.estimatedProgress)}];
    });
}

- (void)observeValueForKeyPath:(NSString *)path ofObject:(id)object change:(NSDictionary *)change context:(void *)ctx {
    [self publish];
}

- (void)mirror {
    if (!_phone || _desktop.loading || _skipMirror || !webURL(_desktop.URL)) return;
    if (![_desktop.URL isEqual:_phone.URL]) [_phone loadRequest:[NSURLRequest requestWithURL:_desktop.URL]];
}

- (void)hide {
    _desktop.superview.hidden = YES;
    if (_phone) {
        inspect(_desktop,@{@"op":@"disable"});
        retire(_phone);
        _phone = nil;
    }
}

- (void)layout:(NSDictionary *)layout {
    NSArray *rects = layout[@"rects"];
    if (!rects.count) { [self hide]; return; }
    place(_desktop, rects[0], layout);
    if (rects.count == 2) {
        if (!_phone) {
            _phone = [self makeView];
            inspect(_desktop,@{@"op":@"enable"});
            [self mirror];
        }
        place(_phone,rects[1],layout);
    } else if (_phone) {
        inspect(_desktop,@{@"op":@"disable"});
        retire(_phone);
        _phone = nil;
    }
}

- (void)webView:(WKWebView *)view decidePolicyForNavigationAction:(WKNavigationAction *)action
    decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
    NSURL *url = action.request.URL;
    BOOL main = !action.targetFrame || action.targetFrame.mainFrame;
    if (!webURL(url)) {
        BOOL embedded = !main && [@[@"about",@"data",@"blob"] containsObject:url.scheme.lowercaseString];
        decide(embedded ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
        return;
    }
    if (!action.targetFrame || (action.navigationType == WKNavigationTypeLinkActivated &&
            (action.modifierFlags & NSEventModifierFlagCommand) && [action.request.HTTPMethod isEqual:@"GET"])) {
        if (action.navigationType == WKNavigationTypeLinkActivated && [action.request.HTTPMethod isEqual:@"GET"])
            [self emit:@"newTab" info:@{@"url":url.absoluteString}];
        decide(WKNavigationActionPolicyCancel);
        return;
    }
    if (@available(macOS 11.3,*)) {
        if (action.shouldPerformDownload) { decide(WKNavigationActionPolicyDownload); return; }
    }
    if (main && view == _desktop) _skipMirror = ![action.request.HTTPMethod isEqual:@"GET"];
    decide(WKNavigationActionPolicyAllow);
}

- (void)webView:(WKWebView *)view decidePolicyForNavigationResponse:(WKNavigationResponse *)response
    decisionHandler:(void (^)(WKNavigationResponsePolicy))decide {
    NSString *disposition = nil;
    if ([response.response isKindOfClass:NSHTTPURLResponse.class])
        disposition = [(NSHTTPURLResponse *)response.response valueForHTTPHeaderField:@"Content-Disposition"];
    if (!response.canShowMIMEType || [disposition.lowercaseString hasPrefix:@"attachment"]) {
        if (@available(macOS 11.3,*)) {
            if (response.forMainFrame && webURL(response.response.URL)) { decide(WKNavigationResponsePolicyDownload); return; }
        }
        decide(WKNavigationResponsePolicyCancel);
        return;
    }
    decide(WKNavigationResponsePolicyAllow);
}

- (void)webView:(WKWebView *)view didFinishNavigation:(WKNavigation *)navigation {
    if (_phone) inspect(view,@{@"op":@"enable"});
    if (view == _desktop) { [self mirror]; [self publish]; }
}

- (void)webView:(WKWebView *)view didFailNavigation:(WKNavigation *)navigation withError:(NSError *)error {
    if (view == _desktop && error.code != NSURLErrorCancelled && !([error.domain isEqual:@"WebKitErrorDomain"] && error.code == 102))
        [self emit:@"error" info:@{@"message":error.localizedDescription}];
}

- (void)webView:(WKWebView *)view didFailProvisionalNavigation:(WKNavigation *)nav withError:(NSError *)error {
    [self webView:view didFailNavigation:nav withError:error];
}

- (void)webViewWebContentProcessDidTerminate:(WKWebView *)view {
    if (view == _desktop) [self emit:@"error" info:@{}];
}

- (void)userContentController:(WKUserContentController *)controller didReceiveScriptMessage:(WKScriptMessage *)msg {
    if (!_phone || !msg.frameInfo.mainFrame || (msg.webView != _desktop && msg.webView != _phone)
        || ![msg.body isKindOfClass:NSDictionary.class]) return;
    NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
    if (now - _lastSample >= 1) { _lastSample = now; _samples = 0; }
    if (_samples++ >= 48 || ![NSJSONSerialization isValidJSONObject:msg.body]) return;
    NSData *data = [NSJSONSerialization dataWithJSONObject:msg.body options:0 error:NULL];
    if (data.length && data.length <= 49152)
        [self emit:@"probe" info:@{@"device":msg.webView == _desktop ? @"desktop":@"mobile",@"data":msg.body}];
}

- (BOOL)visible:(WKWebView *)view {
    return !_disposed && !view.hiddenOrHasHiddenAncestor && view.window.isKeyWindow &&
        !view.window.attachedSheet && [self.key isEqual:self.browser.active];
}

- (void)webView:(WKWebView *)view runOpenPanelWithParameters:(WKOpenPanelParameters *)params
    initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(NSArray<NSURL *> *))done {
    if (![self visible:view] || !frame.mainFrame) { done(nil); return; }
    NSOpenPanel *panel = NSOpenPanel.openPanel;
    panel.message = frame.securityOrigin.host;
    panel.canChooseDirectories = NO;
    panel.allowsMultipleSelection = params.allowsMultipleSelection;
    [panel beginSheetModalForWindow:view.window completionHandler:^(NSModalResponse result) {
        done(result == NSModalResponseOK && !self.disposed ? panel.URLs : nil);
    }];
}

- (void)dialog:(WKWebView *)view frame:(WKFrameInfo *)frame message:(NSString *)text
         input:(NSString *)input cancel:(BOOL)cancel done:(void (^)(BOOL,NSString *))done {
    if (![self visible:view] || !frame.mainFrame) { done(NO,nil); return; }
    NSAlert *alert = [NSAlert new];
    alert.messageText = frame.securityOrigin.host;
    alert.informativeText = text.length > 2000 ? [text substringToIndex:2000] : text;
    NSTextField *field = nil;
    if (input) {
        field = [[NSTextField alloc] initWithFrame:NSMakeRect(0,0,290,26)];
        field.stringValue = input;
        alert.accessoryView = field;
        alert.window.initialFirstResponder = field;
    }
    [alert addButtonWithTitle:@"OK"];
    if (cancel) [alert addButtonWithTitle:[NSLocale.preferredLanguages.firstObject hasPrefix:@"ru"] ? @"Отмена":@"Cancel"];
    [alert beginSheetModalForWindow:view.window completionHandler:^(NSModalResponse result) {
        done(result == NSAlertFirstButtonReturn && !self.disposed, field.stringValue);
    }];
}

- (void)webView:(WKWebView *)v runJavaScriptAlertPanelWithMessage:(NSString *)message
    initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(void))done {
    [self dialog:v frame:frame message:message input:nil cancel:NO done:^(BOOL ok,NSString *s){ done(); }];
}
- (void)webView:(WKWebView *)v runJavaScriptConfirmPanelWithMessage:(NSString *)message
    initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(BOOL))done {
    [self dialog:v frame:frame message:message input:nil cancel:YES done:^(BOOL ok,NSString *s){ done(ok); }];
}
- (void)webView:(WKWebView *)v runJavaScriptTextInputPanelWithPrompt:(NSString *)prompt defaultText:(NSString *)text
    initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(NSString *))done {
    [self dialog:v frame:frame message:prompt input:text ?: @"" cancel:YES done:^(BOOL ok,NSString *s){ done(ok ? s:nil); }];
}

- (void)webView:(WKWebView *)view navigationAction:(WKNavigationAction *)action didBecomeDownload:(WKDownload *)download API_AVAILABLE(macos(11.3)) {
    download.delegate = self;
}
- (void)webView:(WKWebView *)view navigationResponse:(WKNavigationResponse *)response didBecomeDownload:(WKDownload *)download API_AVAILABLE(macos(11.3)) {
    download.delegate = self;
}

- (void)download:(WKDownload *)download decideDestinationUsingResponse:(NSURLResponse *)response
    suggestedFilename:(NSString *)name completionHandler:(void (^)(NSURL *))done API_AVAILABLE(macos(11.3)) {
    if (![self visible:_desktop] || download.webView != _desktop || !webURL(response.URL)) {
        done(nil);
        return;
    }
    NSSavePanel *panel = NSSavePanel.savePanel;
    panel.message = response.URL.host;
    panel.nameFieldStringValue = name.lastPathComponent;
    panel.extensionHidden = NO;
    [panel beginSheetModalForWindow:_desktop.window completionHandler:^(NSModalResponse result) {
        NSURL *url = result == NSModalResponseOK && !self.disposed ? panel.URL : nil;
        if (url) [self.downloads setObject:url.lastPathComponent forKey:download];
        [self emit:@"download" info:@{@"name":url.lastPathComponent ?: name,@"status":url ? @"started":@"cancelled"}];
        done(url);
    }];
}

- (void)downloadEnded:(WKDownload *)download status:(NSString *)status {
    NSString *name = [_downloads objectForKey:download];
    if (name) [self emit:@"download" info:@{@"name":name,@"status":status}];
    [_downloads removeObjectForKey:download];
}
- (void)downloadDidFinish:(WKDownload *)download { [self downloadEnded:download status:@"finished"]; }
- (void)download:(WKDownload *)download didFailWithError:(NSError *)error resumeData:(NSData *)data {
    [self downloadEnded:download status:@"failed"];
}

- (void)command:(NSDictionary *)c {
    NSString *op = c[@"op"];
    if ([op isEqual:@"load"]) {
        NSURL *url = [NSURL URLWithString:c[@"url"]];
        if (webURL(url)) [_desktop loadRequest:[NSURLRequest requestWithURL:url]];
    } else if ([op isEqual:@"layout"]) [self layout:c];
    else if ([op isEqual:@"back"]) [_desktop goBack];
    else if ([op isEqual:@"forward"]) [_desktop goForward];
    else if ([op isEqual:@"reload"]) { [_desktop reload]; [_phone reload]; }
    else if ([op isEqual:@"stop"]) { [_desktop stopLoading]; [_phone stopLoading]; }
    else if ([op isEqual:@"focus"]) [_desktop.window makeFirstResponder:_desktop];
    else if ([op isEqual:@"zoom"]) _desktop.pageZoom = MAX(0.25,MIN(5,[c[@"zoom"] doubleValue]));
    else if ([op isEqual:@"find"]) {
        WKFindConfiguration *config = [WKFindConfiguration new];
        config.backwards = [c[@"backwards"] boolValue];
        config.wraps = YES;
        [_desktop findString:c[@"text"] withConfiguration:config completionHandler:^(WKFindResult *result){
            [self emit:@"find" info:@{@"found":@(result.matchFound)}];
        }];
    } else if ([op isEqual:@"probe"] && _phone) {
        if (![c[@"target"] isEqual:@"mobile"]) inspect(_desktop,c[@"command"]);
        if (![c[@"target"] isEqual:@"desktop"]) inspect(_phone,c[@"command"]);
    }
}
@end

@implementation JDEBrowser
- (void)emit:(NSString *)name tab:(NSString *)tab info:(NSDictionary *)info {
    WKWebView *host = _host;
    if (!host || !tab) return;
    NSMutableDictionary *event = [info mutableCopy];
    event[@"kind"] = @"browser";
    event[@"event"] = name;
    event[@"tab"] = tab;
    NSData *encoded = [NSJSONSerialization dataWithJSONObject:event options:0 error:NULL];
    NSString *payload = [[NSString alloc] initWithData:encoded encoding:NSUTF8StringEncoding];
    if (!payload) return;
    [host callAsyncJavaScript:@"globalThis.__vscodeWebviewHost.post('message',{message:payload,buffers:[]})"
                    arguments:@{@"payload":payload} inFrame:nil inContentWorld:WKContentWorld.pageWorld completionHandler:nil];
}

- (BOOL)shortcut:(NSEvent *)event {
    if (!_host || _host.hiddenOrHasHiddenAncestor || event.window != _host.window || !_host.window.isKeyWindow) return NO;
    NSResponder *responder = _host.window.firstResponder;
    if (![responder isKindOfClass:NSView.class] || ![(NSView *)responder isDescendantOf:_host]) return NO;
    NSEventModifierFlags flags = event.modifierFlags;
    NSString *key = event.charactersIgnoringModifiers.lowercaseString;
    NSString *action = nil;
    if (flags & NSEventModifierFlagCommand) {
        if (flags & NSEventModifierFlagOption) {
            if ([key isEqual:@"i"]) action = @"inspector";
        } else if (flags & NSEventModifierFlagShift) {
            action = @{@"t":@"restoreClosed",@"{":@"previous",@"}":@"next"}[key];
        } else {
            action = @{@"d":@"bookmark",@"l":@"location",@"t":@"new",@"w":@"close",@"f":@"find",@"r":@"reload",
                @"=":@"in",@"-":@"out",@"0":@"resetZoom",@"[":@"back",@"]":@"forward"}[key];
        }
    } else if (flags & NSEventModifierFlagControl && event.keyCode == 48)
        action = flags & NSEventModifierFlagShift ? @"previous":@"next";
    if (!action) return NO;
    if ([@[@"location",@"find",@"new",@"close",@"restoreClosed"] containsObject:action])
        [_host.window makeFirstResponder:_host];
    [self emit:@"shortcut" tab:_active ?: @"" info:@{@"key":action}];
    return YES;
}

- (instancetype)initForHost:(WKWebView *)host scope:(NSString *)scope probe:(NSString *)probe console:(NSString *)console {
    if (!(self = [super init])) return nil;
    _host = host;
    _scope = [scope copy];
    _probe = [probe copy];
    _consoleScript = [console copy];
    _tabs = [NSMutableDictionary dictionary];
    _store = storeForScope(scope);
    __weak JDEBrowser *weakSelf = self;
    _monitor = [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown handler:^NSEvent *(NSEvent *event) {
        return [weakSelf shortcut:event] ? nil : event;
    }];
    return self;
}

- (void)command:(NSDictionary *)c {
    NSString *key = c[@"tab"], *op = c[@"op"];
    if (!key.length || key.length > 64) return;
    JDEBrowserTab *tab = _tabs[key];
    if ([op isEqual:@"close"]) {
        [tab close];
        [_tabs removeObjectForKey:key];
        if ([_active isEqual:key]) _active = nil;
        return;
    }
    if ([op isEqual:@"clearData"]) {
        [_store removeDataOfTypes:WKWebsiteDataStore.allWebsiteDataTypes modifiedSince:NSDate.distantPast completionHandler:^{
            [self emit:@"cleared" tab:key info:@{}];
        }];
        return;
    }
    if ([op isEqual:@"layout"] && ![key isEqual:_active]) {
        [_tabs[_active ?: @""] hide];
        _active = [key copy];
    }
    if (!tab && _tabs.count < 16 && ([op isEqual:@"load"] || ([op isEqual:@"layout"] && [c[@"rects"] count]))) {
        tab = [[JDEBrowserTab alloc] initFor:self key:key];
        _tabs[key] = tab;
    }
    [tab command:c];
}

- (void)close {
    if (_monitor) [NSEvent removeMonitor:_monitor];
    _monitor = nil;
    _host = nil;
    for (JDEBrowserTab *tab in _tabs.allValues) [tab close];
    [_tabs removeAllObjects];
}
@end

static char sessionKey;

void jde_horizon_dispose(WKWebView *host) {
    JDEBrowser *browser = objc_getAssociatedObject(host,&sessionKey);
    [browser close];
    objc_setAssociatedObject(host,&sessionKey,nil,OBJC_ASSOCIATION_RETAIN_NONATOMIC);
}

// Only the pinned offline module can issue these type-checked commands.
// Rust owns host and all input strings until the call returns.
void jde_horizon_command(WKWebView *host, NSString *scope, NSString *json, NSString *probe, NSString *consoleScript) {
    NSDictionary *cmd = [NSJSONSerialization JSONObjectWithData:[json dataUsingEncoding:NSUTF8StringEncoding] options:0 error:NULL];
    if (![cmd isKindOfClass:NSDictionary.class]) return;
    JDEBrowser *browser = objc_getAssociatedObject(host,&sessionKey);
    if (![browser.scope isEqual:scope]) {
        [browser close];
        browser = [[JDEBrowser alloc] initForHost:host scope:scope probe:probe console:consoleScript];
        objc_setAssociatedObject(host,&sessionKey,browser,OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    }
    [browser command:cmd];
}
