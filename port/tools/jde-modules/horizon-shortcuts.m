// Exercise the real Horizon event filter without stealing focus. Only the
// window's key status and the outbound bridge are controlled by this test.
#import "../../../native/crates/app/src/webview/horizon.m"

@interface FocusWindow : NSWindow
@property BOOL keyForTest;
@end
@implementation FocusWindow
- (BOOL)isKeyWindow { return self.keyForTest; }
@end

@interface FocusBrowser : JDEBrowser
@property NSUInteger delivered;
@end
@implementation FocusBrowser
- (void)emit:(NSString *)name tab:(NSString *)tab info:(NSDictionary *)info {
    NSCAssert([name isEqualToString:@"shortcut"] && [info[@"key"] isEqualToString:@"close"], @"Unexpected action");
    NSCAssert([self.active isEqualToString:tab], @"Wrong destination");
    NSCAssert(self.host.window.firstResponder == self.host, @"Focus did not return to the browser controls");
    self.delivered++;
}
@end

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        NSRect rect = NSMakeRect(0, 0, 640, 480);
        FocusWindow *window = [[FocusWindow alloc] initWithContentRect:rect styleMask:NSWindowStyleMaskTitled
            backing:NSBackingStoreBuffered defer:NO];
        window.keyForTest = YES;
        WKWebViewConfiguration *config = [WKWebViewConfiguration new];
        config.websiteDataStore = [WKWebsiteDataStore nonPersistentDataStore];
        WKWebView *host = [[WKWebView alloc] initWithFrame:rect configuration:config];
        WKWebView *guest = [[WKWebView alloc] initWithFrame:rect configuration:config];
        [window.contentView addSubview:host];
        NSView *box = [[NSView alloc] initWithFrame:rect];
        [host addSubview:box];
        [box addSubview:guest];
        NSTextView *shell = [[NSTextView alloc] initWithFrame:rect];
        [window.contentView addSubview:shell];
        FocusBrowser *browser = [FocusBrowser new];
        browser.host = host;
        NSEvent *event = [NSEvent keyEventWithType:NSEventTypeKeyDown location:NSZeroPoint
            modifierFlags:NSEventModifierFlagCommand timestamp:1 windowNumber:window.windowNumber
            context:nil characters:@"w" charactersIgnoringModifiers:@"w" isARepeat:NO keyCode:13];
        NSUInteger expected = 0;
        for (NSString *tab in @[@"t2", @"t1"]) {
            browser.active = tab;
            for (NSView *source in @[host, guest, shell]) {
                NSCAssert([window makeFirstResponder:source] && window.firstResponder == source, @"Invalid focus fixture");
                BOOL consumed = [browser shortcut:event];
                NSCAssert(consumed == (source != shell), @"Window and Horizon disagree about the shortcut owner");
                if (source != shell) expected++;
                NSCAssert(browser.delivered == expected, @"Wrong number of shortcuts");
                if (source == shell) NSCAssert(window.firstResponder == shell, @"JDE lost focus");
            }
        }
        [window makeFirstResponder:guest];
        host.hidden = YES;
        NSCAssert(![browser shortcut:event], @"Hidden browser claimed the shortcut");
        host.hidden = NO;
        window.keyForTest = NO;
        NSCAssert(![browser shortcut:event] && browser.delivered == 4, @"Inactive window claimed the shortcut");
        puts("Horizon Cmd+W passed for two tab IDs, host, guest, shell, hidden and inactive states");
    }
    return 0;
}
