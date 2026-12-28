// Real WebKit navigation, local site and inspector. An offscreen AppKit
// window stands in for GPUI, with a private data store even for its host.
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <math.h>

extern void jde_horizon_command(WKWebView *, NSString *, NSString *, NSString *, NSString *);
extern void jde_horizon_dispose(WKWebView *);

static NSString *baseURL, *probe, *consoleScript;
static void check(BOOL ok, NSString *message) {
    if (ok) return;
    fprintf(stderr, "Horizon WebKit test failed: %s\n", message.UTF8String);
    exit(1);
}

static void until(NSString *description, BOOL (^done)(void)) {
    NSDate *limit = [NSDate dateWithTimeIntervalSinceNow:10];
    for (;;) {
        @autoreleasepool {
            if (done()) return;
            check(limit.timeIntervalSinceNow > 0, description);
            [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.015]];
        }
    }
}

static id evaluate(WKWebView *view, NSString *script) {
    __block id result;
    __block BOOL finished = NO;
    [view evaluateJavaScript:script completionHandler:^(id value, NSError *error) {
        check(!error, error.localizedDescription);
        result = value;
        finished = YES;
    }];
    until(@"evaluate JavaScript", ^{ return finished; });
    return result;
}

static void collect(NSView *root, NSMutableArray<WKWebView *> *views) {
    for (NSView *child in root.subviews) {
        if ([child isKindOfClass:WKWebView.class]) [views addObject:(WKWebView *)child];
        else collect(child, views);
    }
}

@interface Fixture : NSObject <WKScriptMessageHandler>
@property(strong) NSWindow *window;
@property(strong) WKWebView *host;
@property(copy) NSString *scope;
@property(strong) NSMutableArray<NSDictionary *> *events;
@end

@implementation Fixture
- (instancetype)init {
    if (!(self = [super init])) return nil;
    _scope = [@"temporary:" stringByAppendingString:NSUUID.UUID.UUIDString];
    _events = [NSMutableArray array];
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    [config.userContentController addScriptMessageHandler:self name:@"testSink"];
    NSRect frame = NSMakeRect(0, 0, 1200, 800);
    _window = [[NSWindow alloc] initWithContentRect:frame styleMask:NSWindowStyleMaskBorderless
                                           backing:NSBackingStoreBuffered defer:NO];
    _window.releasedWhenClosed = NO;
    _host = [[WKWebView alloc] initWithFrame:frame configuration:config];
    _window.contentView = _host;
    [_host loadHTMLString:@"<!doctype html><title>Ready</title><script>"
        "window.__vscodeWebviewHost={post(channel,payload){"
        "if(channel==='message') webkit.messageHandlers.testSink.postMessage(JSON.parse(payload.message))"
        "}}</script>" baseURL:nil];
    until(@"host document", ^BOOL{ return !self.host.loading && [self.host.title isEqual:@"Ready"]; });
    return self;
}

- (void)userContentController:(WKUserContentController *)controller
     didReceiveScriptMessage:(WKScriptMessage *)message {
    NSDictionary *body = message.body;
    check(message.webView == _host && message.frameInfo.mainFrame, @"only the host may post events");
    if ([body[@"action"] isEqual:@"horizon_browser"]) {
        [self send:body];
        return;
    }
    check([body isKindOfClass:NSDictionary.class] && [body[@"kind"] isEqual:@"browser"]
          && !body[@"action"], @"browser events cannot invoke editor actions");
    [_events addObject:body];
}

- (void)send:(NSDictionary *)command {
    NSData *data = [NSJSONSerialization dataWithJSONObject:command options:0 error:NULL];
    NSString *json = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
    jde_horizon_command(_host, _scope, json, probe, consoleScript);
}

- (void)layout:(NSString *)tab dual:(BOOL)dual {
    NSDictionary *desktop = @{@"x":@8, @"y":@58, @"w":@768, @"h":@480, @"scale":@0.6};
    NSDictionary *mobile = @{@"x":@804, @"y":@58, @"w":@273, @"h":@591, @"scale":@0.7};
    [self send:@{@"op":@"layout", @"tab":tab, @"width":@1200, @"height":@800,
                 @"rects":dual ? @[desktop,mobile] : @[desktop]}];
}

- (NSArray<WKWebView *> *)guests {
    NSMutableArray *views = [NSMutableArray array];
    collect(_host, views);
    return views;
}

- (NSDictionary *)event:(NSString *)name tab:(NSString *)tab {
    for (NSDictionary *entry in _events.reverseObjectEnumerator) {
        if ([entry[@"event"] isEqual:name] && [entry[@"tab"] isEqual:tab]) return entry;
    }
    return nil;
}

- (WKWebView *)load:(NSString *)path tab:(NSString *)tab {
    NSString *url = [baseURL stringByAppendingString:path];
    [self layout:tab dual:NO];
    [_events removeAllObjects];
    [self send:@{@"op":@"load", @"url":url, @"tab":tab}];
    until([@"completed navigation " stringByAppendingString:path], ^BOOL{
        NSDictionary *message = [self event:@"navigation" tab:tab];
        return [message[@"url"] isEqual:url] && ![message[@"loading"] boolValue]
            && [message[@"title"] hasPrefix:[path substringFromIndex:1]];
    });
    for (WKWebView *view in self.guests)
        if ([view.URL.absoluteString isEqual:url]) return view;
    check(NO, @"live WebKit view");
    return nil;
}

- (BOOL)received:(NSString *)type device:(NSString *)device containing:(NSString *)needle {
    for (NSDictionary *entry in _events) {
        if (![entry[@"event"] isEqual:@"probe"] || ![entry[@"device"] isEqual:device]) continue;
        NSDictionary *data = entry[@"data"];
        if ([data[@"type"] isEqual:type] && [data.description containsString:needle]) return YES;
    }
    return NO;
}

- (void)dispose {
    jde_horizon_dispose(_host);
    check(self.guests.count == 0, @"dispose detaches all browsing surfaces");
    [_host.configuration.userContentController removeScriptMessageHandlerForName:@"testSink"];
    [_window close];
    _window.contentView = nil;
    _host = nil;
}
@end

static void verifyNavigation(Fixture *session, WKWebView *page) {
    check([evaluate(page, @"typeof acquireVsCodeApi==='undefined' && "
        "typeof __vscodeWebviewHost==='undefined' && typeof __jdeHorizonProbe==='undefined' && "
        "!window.webkit?.messageHandlers?.testSink && !window.webkit?.messageHandlers?.horizonProbe "
        "&& top===self && !opener") boolValue], @"site has neither host nor inspector privileges");
    [session send:@{@"op":@"focus", @"tab":@"t1"}];
    until(@"first responder belongs to the browser", ^BOOL{
        NSResponder *r = session.window.firstResponder;
        return r == page || ([r isKindOfClass:NSView.class] && [(NSView *)r isDescendantOf:page]);
    });
    [session send:@{@"op":@"zoom", @"tab":@"t1", @"zoom":@1.2}];
    until(@"zoom", ^BOOL{ return fabs(page.pageZoom - 1.2) < 0.001; });
    [session send:@{@"op":@"zoom", @"tab":@"t1", @"zoom":@1}];
    [session send:@{@"op":@"find", @"tab":@"t1", @"text":@"Horizon fixture", @"backwards":@NO}];
    until(@"find result", ^BOOL{ return [[session event:@"find" tab:@"t1"][@"found"] boolValue]; });
    NSString *oldTitle = page.title;
    [session send:@{@"op":@"reload", @"tab":@"t1"}];
    until(@"reload changed document", ^BOOL{
        return !page.loading && [page.title hasPrefix:@"one-"] && ![page.title isEqual:oldTitle];
    });
    WKWebView *next = [session load:@"/two" tab:@"t1"];
    check(next == page && page.canGoBack, @"tab reused its navigation stack");
    [session send:@{@"op":@"back", @"tab":@"t1"}];
    until(@"back", ^BOOL{ return [page.URL.path isEqual:@"/one"] && !page.loading && page.canGoForward; });
    [session send:@{@"op":@"forward", @"tab":@"t1"}];
    until(@"forward", ^BOOL{ return [page.URL.path isEqual:@"/two"] && !page.loading; });
    for (NSString *url in @[@"file:///not-a-real-file", @"javascript:document.title='wrong'",
                            @"vscode-webview://blocked/", @"data:text/plain,blocked"]) {
        [session send:@{@"op":@"load", @"tab":@"t1", @"url":url}];
    }
    [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.18]];
    check([page.URL.path isEqual:@"/two"] && [page.title hasPrefix:@"two-"], @"reject privileged URL schemes");
    puts("OK navigation, focus, find, zoom, reload, history, isolation from editor and inspector");
}

static void verifyInspector(Fixture *session, WKWebView *page) {
    [session layout:@"t1" dual:YES];
    until(@"desktop and phone inspector", ^BOOL{
        return [session received:@"tree" device:@"desktop" containing:@"h1"]
            && [session received:@"tree" device:@"mobile" containing:@"h1"];
    });
    WKWebView *phone = nil;
    for (WKWebView *guest in session.guests) if (guest != page) phone = guest;
    check(phone && [phone.URL isEqual:page.URL], @"both views show the same URL");
    check([evaluate(phone, @"innerWidth") intValue] < [evaluate(page, @"innerWidth") intValue],
          @"logical viewport widths differ");
    evaluate(page, @"console.error('inspector-fixture'); fetch('/data').catch(()=>{}); true");
    until(@"network and console telemetry", ^BOOL{
        return [session received:@"console" device:@"desktop" containing:@"inspector-fixture"]
            && [session received:@"network" device:@"desktop" containing:@"/data"];
    });
    [session layout:@"t1" dual:NO];
    until(@"mobile surface retired", ^BOOL{
        return session.guests.count == 1 || phone.hiddenOrHasHiddenAncestor;
    });
    puts("OK dual viewport, DOM, network and console");
}

static void verifyStorage(Fixture *session, WKWebView *page) {
    NSString *present = @"document.cookie.includes('test=private') && localStorage.getItem('test')==='private'";
    check([evaluate(page, @"document.cookie='test=private;path=/'; localStorage.test='private';"
        "document.cookie.includes('test=private') && localStorage.test==='private'") boolValue],
        @"fixture initialized its own cookie jar");
    WKWebView *other = [session load:@"/one" tab:@"t2"];
    check([evaluate(other, present) boolValue], @"same project shares its browser profile across tabs");
    [session layout:@"t1" dual:NO];
    [session send:@{@"op":@"close", @"tab":@"t2"}];
    Fixture *second = [Fixture new];
    WKWebView *isolated = [second load:@"/one" tab:@"t1"];
    check([evaluate(isolated, @"!document.cookie && localStorage.getItem('test')===null") boolValue],
          @"a second project has its own cookies and storage");
    [second dispose];
    check([evaluate(page, present) boolValue], @"switching projects preserved the first session");
    [session send:@{@"op":@"clearData", @"tab":@"t1"}];
    until(@"clear site data", ^BOOL{ return [session event:@"cleared" tab:@"t1"] != nil; });
    WKWebView *fresh = [session load:@"/one" tab:@"t3"];
    check([evaluate(fresh, @"!document.cookie && localStorage.getItem('test')===null") boolValue],
          @"new tabs no longer receive cleared website data");
    puts("OK same-profile continuity, project isolation, explicit clear and disposal");
}

static NSString *asset(NSString *path) {
    NSError *error = nil;
    NSString *text = [NSString stringWithContentsOfFile:path encoding:NSUTF8StringEncoding error:&error];
    check(text.length > 0, error.localizedDescription ?: path);
    return text;
}

// Check what WebKit paints, not just what JavaScript reports as innerWidth.
// Both viewports use the same page. Its background switches at 500 CSS px.
static void verifyPaint(WKWebView *page, BOOL mobile) {
    until(@"fixture loaded for painting", ^BOOL{
        return !page.loading && [page.title hasPrefix:@"one-"];
    });
    WKSnapshotConfiguration *config = [WKSnapshotConfiguration new];
    config.rect = NSMakeRect(NSMidX(page.bounds), NSMidY(page.bounds), 8, 8);
    __block NSImage *snapshot = nil;
    [page takeSnapshotWithConfiguration:config completionHandler:^(NSImage *image, NSError *error) {
        check(image != nil, error.localizedDescription ?: @"missing WebKit snapshot");
        snapshot = image;
    }];
    until(@"guest pixels", ^BOOL{ return snapshot != nil; });
    NSBitmapImageRep *bitmap = [NSBitmapImageRep imageRepWithData:snapshot.TIFFRepresentation];
    NSColor *sample = [[bitmap colorAtX:bitmap.pixelsWide/2 y:bitmap.pixelsHigh/2]
                       colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
    CGFloat contrast = sample.greenComponent - sample.blueComponent;
    check(sample.alphaComponent > 0.9 && (mobile ? contrast > 0.4 : contrast < -0.4),
          mobile ? @"mobile paint" : @"desktop paint");
}

// Exercise both halves together. The offline page has the production CSP,
// CSS, controls and inspector. Only the workbench's state store is a fixture.
static void verifyChrome(Fixture *session) {
    NSString *html = asset(@"modules/horizon/ui/index.html");
    NSString *shim = @"window.deliver=data=>dispatchEvent(new MessageEvent('message',{data}));"
        "window.__vscodeWebviewHost={post:(channel,e)=>deliver(JSON.parse(e.message))};"
        "window.acquireVsCodeApi=()=>({postMessage(m){"
        "if(m.action==='horizon_browser')webkit.messageHandlers.testSink.postMessage(m);"
        "if(m.action==='horizon_navigator')window.rows=m.rows;"
        "if(m.operation==='save')setTimeout(()=>deliver({kind:'state',id:m.id,revision:m.revision+1}),1);"
        "}});";
    NSDictionary *replacements = @{
        @"<!--CSP-->":asset(@"native/crates/app/src/workbench/jde_modules/panel_csp.html"),
        @"<!--TRANSIT-->":asset(@"port/preview/icons/pebble/horizon.svg"),
        @"/*CSS*/":[@[asset(@"modules/strata/ui/fonts.css"),asset(@"modules/horizon/ui/style.css"),
                       asset(@"modules/horizon/ui/inspector.css")] componentsJoinedByString:@"\n"],
        @"/*JS*/":[@[shim,asset(@"modules/horizon/ui/inspector.js"),asset(@"modules/horizon/ui/app.js")]
                   componentsJoinedByString:@"\n;\n"]
    };
    for (NSString *marker in replacements)
        html = [html stringByReplacingOccurrencesOfString:marker withString:replacements[marker]];
    WKWebView *host = session.host;
    [host loadHTMLString:html baseURL:nil];
    until(@"offline Horizon shell", ^BOOL{ return !host.loading && [host.title isEqual:@"JDE Horizon"]; });
    evaluate(host,@"deliver({kind:'state',id:'',revision:0,locale:'ru',project:'Nord',horizonNavigator:1,servers:[],"
        "value:{tabs:[{id:'t1',url:'',title:''}],active:'t1',bookmarks:[],history:[],servers:[],"
        "settings:{search:'google',restore:true,history:true,zoom:100,home:''}}});true");
    check([evaluate(host,@"rows.some(x=>x.kind==='webtab') && document.documentElement.lang==='ru'") boolValue],@"Russian tab tree");
    evaluate(host,[NSString stringWithFormat:@"let input=document.getElementById('location'); input.focus();"
        "input.value='%@/one';input.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}));true",baseURL]);
    until(@"address bar to native guest and title back to sidebar", ^BOOL{
        return [evaluate(host,@"rows.some(x=>x.kind==='webtab'&&x.label.startsWith('one-'))") boolValue];
    });
    WKWebView *desktop = session.guests.firstObject;
    check(desktop && !desktop.hiddenOrHasHiddenAncestor,@"visible desktop");
    evaluate(host,@"document.querySelector('[data-cmd=inspector]').click();true");
    until(@"real DOM in the shared navigator", ^BOOL{
        return session.guests.count==2 && [evaluate(host,@"rows.some(x=>x.kind==='dom'&&x.label.includes('h1'))") boolValue];
    });
    for (WKWebView *page in session.guests) {
        NSRect frame = [page.superview convertRect:page.superview.bounds toView:host];
        double top = host.isFlipped ? NSMinY(frame) : NSHeight(host.bounds)-NSMaxY(frame);
        check(top >= 50 && top+NSHeight(frame) <= 664,@"guests do not cover toolbar or developer tools");
        int expected = page == desktop ? 1280 : 390;
        int actual = [evaluate(page,@"innerWidth") intValue];
        check(abs(actual-expected)<=2,[NSString stringWithFormat:@"expected viewport %d, got %d",expected,actual]);
        verifyPaint(page, page != desktop);
    }
    evaluate(host,@"document.querySelector('[data-cmd=options]').click();true");
    until(@"menu over page",^BOOL{ return session.guests.count==1 && desktop.hiddenOrHasHiddenAncestor; });
    evaluate(host,@"document.querySelector('[data-cmd=return]').click();true");
    until(@"return from menu",^BOOL{ return session.guests.count==2 && !desktop.hiddenOrHasHiddenAncestor; });
    for (WKWebView *page in session.guests) verifyPaint(page, page != desktop);

    // Reopen the site after moving the browser into a narrow editor group.
    evaluate(host,@"document.querySelector('[data-cmd=inspector]').click();true");
    until(@"back to panorama", ^BOOL{
        return session.guests.count == 1 && [evaluate(desktop, @"innerWidth") intValue] == 1200;
    });
    evaluate(host,@"document.querySelector('[data-cmd=options]').click();true");
    until(@"hide guest before resize", ^BOOL{ return desktop.hiddenOrHasHiddenAncestor; });
    [session.window setContentSize:NSMakeSize(564,748)];
    until(@"compact controls", ^BOOL{ return [evaluate(host, @"innerWidth") intValue] == 564; });
    evaluate(host,@"document.querySelector('[data-cmd=return]').click();true");
    until(@"split view after menu", ^BOOL{
        return !desktop.hiddenOrHasHiddenAncestor && [evaluate(desktop, @"innerWidth") intValue] == 564;
    });
    verifyPaint(desktop, NO);
    [session dispose];
    puts("OK real offline panel + WebKit, URL, title, RU tree, DOM, viewport sizes, desktop/mobile paint, overlays and split width");
}

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        check(argc == 2, @"run through native.sh");
        baseURL = [NSString stringWithUTF8String:argv[1]];
        check([baseURL hasPrefix:@"http://127.0.0.1:"], @"loopback fixture");
        probe = [NSString stringWithContentsOfFile:@"native/crates/app/src/webview/horizon-probe.js"
                                         encoding:NSUTF8StringEncoding error:NULL];
        consoleScript = [NSString stringWithContentsOfFile:@"native/crates/app/src/webview/horizon-console.js"
                                                 encoding:NSUTF8StringEncoding error:NULL];
        check(probe.length && consoleScript.length, @"production inspector scripts");
        [NSApplication.sharedApplication setActivationPolicy:NSApplicationActivationPolicyProhibited];
        __weak WKWebView *host;
        __weak WKWebView *guest;
        @autoreleasepool {
            Fixture *session = [Fixture new];
            WKWebView *page = [session load:@"/one" tab:@"t1"];
            host = session.host;
            guest = page;
            verifyNavigation(session, page);
            verifyInspector(session, page);
            verifyStorage(session, page);
            [session dispose];
        }
        until(@"release host and guest WebKit views", ^BOOL{ return !host && !guest; });
        puts("OK closed WebKit views released");
        verifyChrome([Fixture new]);
    }
    return 0;
}
