#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>

// Only the initial, locally constructed document may navigate. The server
// turns links into inert fragments so WebKit never sees a remote resource.
@interface DeskLetterView : WKWebView <WKNavigationDelegate>
@property(nonatomic) NSInteger loadState;
@property(nonatomic,strong) WKNavigation *documentLoad;
@end

@implementation DeskLetterView
- (void)willOpenMenu:(NSMenu *)menu withEvent:(NSEvent *)event {
    // Don't hand fragments, attachments or links to WebKit's open/download actions.
    for (NSMenuItem *item in menu.itemArray) {
        if (item.action != @selector(copy:) && ![item.identifier isEqualToString:@"WKMenuItemIdentifierCopy"])
            [menu removeItem:item];
    }
}
- (void)webView:(WKWebView *)webView decidePolicyForNavigationAction:(WKNavigationAction *)action
        decisionHandler:(void (^)(WKNavigationActionPolicy))reply {
    NSURL *url = action.request.URL;
    if (action.navigationType == WKNavigationTypeOther && action.targetFrame.isMainFrame &&
        [url.absoluteString isEqualToString:@"about:blank"] && self.loadState == 0) {
        reply(WKNavigationActionPolicyAllow);
        return;
    }
    reply(WKNavigationActionPolicyCancel);
    NSString *prefix = @"about:blank#desk-link-";
    NSString *addressToken = url.absoluteString;
    if (action.navigationType != WKNavigationTypeLinkActivated || !action.sourceFrame.isMainFrame ||
        ![addressToken hasPrefix:prefix] || addressToken.length > 20000 || !self.window) return;
    NSData *raw = [[NSData alloc] initWithBase64EncodedString:[addressToken substringFromIndex:prefix.length] options:0];
    NSString *address = [[NSString alloc] initWithData:raw encoding:NSUTF8StringEncoding];
    NSURL *link = address ? [NSURL URLWithString:address] : nil;
    if (!link.host.length || link.user || link.password ||
        !([link.scheme.lowercaseString isEqualToString:@"https"] || [link.scheme.lowercaseString isEqualToString:@"http"])) return;
    NSAlert *alert = [[NSAlert alloc] init];
    alert.messageText = [NSString stringWithFormat:@"Перейти на %@?", link.host];
    alert.informativeText = link.absoluteString;
    [alert addButtonWithTitle:@"Отмена"];
    [alert addButtonWithTitle:@"Открыть в браузере"];
    [alert beginSheetModalForWindow:self.window completionHandler:^(NSModalResponse result) {
        if (result == NSAlertSecondButtonReturn) [[NSWorkspace sharedWorkspace] openURL:link];
    }];
}
- (void)webView:(WKWebView *)web didFinishNavigation:(WKNavigation *)nav {
    if (nav == self.documentLoad) self.loadState = 1;
}
- (void)webView:(WKWebView *)web didFailNavigation:(WKNavigation *)nav withError:(NSError *)error {
    if (nav == self.documentLoad) self.loadState = -1;
}
- (void)webView:(WKWebView *)web didFailProvisionalNavigation:(WKNavigation *)nav withError:(NSError *)error {
    if (nav == self.documentLoad) self.loadState = -1;
}
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)web {
    self.loadState = -1;
}
@end

// Rust owns one retained reference. The view hierarchy may be detached
// independently of this handle when the GPUI window is torn down.
void *desk_letter_new(void) {
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    config.defaultWebpagePreferences.allowsContentJavaScript = NO;
    config.preferences.javaScriptCanOpenWindowsAutomatically = NO;
    config.preferences.fraudulentWebsiteWarningEnabled = NO;
    DeskLetterView *web = [[DeskLetterView alloc] initWithFrame:NSMakeRect(0,0,320,240) configuration:config];
    web.navigationDelegate = web;
    web.allowsLinkPreview = NO;
    web.allowsBackForwardNavigationGestures = NO;
    return (__bridge_retained void *)web;
}

void desk_letter_load(void *ptr, const uint8_t *bytes, size_t count) {
    DeskLetterView *web = (__bridge DeskLetterView *)ptr;
    NSString *fragment = [[NSString alloc] initWithBytes:bytes length:count encoding:NSUTF8StringEncoding];
    if (!fragment) { web.loadState = -1; return; }
    NSString *head = @"<!doctype html><html lang='ru'><head><meta charset='utf-8'>"
        @"<meta http-equiv='Content-Security-Policy' content=\"default-src 'none'; script-src 'none'; style-src 'unsafe-inline'; img-src data:; connect-src 'none'; base-uri 'none'; form-action 'none'; frame-src 'none'; object-src 'none'\">"
        @"<meta name='referrer' content='no-referrer'><meta http-equiv='x-dns-prefetch-control' content='off'>"
        @"<style>html{background:#fff;color:#1b1d22;font:15px/1.48 -apple-system,sans-serif;overflow-wrap:anywhere}"
        @"body{margin:0;padding:14px 16px 24px}*{box-sizing:border-box;max-width:100%!important}"
        @"img{height:auto;vertical-align:middle}table{border-spacing:0;border-collapse:collapse}"
        @"table[role=presentation]{margin-inline:auto}table:not([role]) th,table:not([role]) th~td{background:#f2f4f8}"
        @"th,td{vertical-align:top}table:not([cellpadding]):not([role])>tbody>tr>td,th{padding:4px 7px}"
        @"p{margin:0 0 .85em}p:last-child{margin-bottom:0}h1,h2,h3,h4{line-height:1.24;margin:.6em 0 .42em}"
        @"a[href]{color:#1f51c7;text-decoration:underline;cursor:pointer}pre{white-space:pre-wrap}"
        @"blockquote{border-left:3px solid #dfe4ea;margin:1em 0;padding-left:1em;color:#484d57}"
        @"body>:first-child{margin-top:0}</style></head><body>";
    web.loadState = 0;
    web.hidden = YES;
    web.documentLoad = [web loadHTMLString:[[head stringByAppendingString:fragment] stringByAppendingString:@"</body></html>"] baseURL:nil];
    if (!web.documentLoad) web.loadState = -1;
}
int desk_letter_state(void *ptr) {
    return (int)((__bridge DeskLetterView *)ptr).loadState;
}
void desk_letter_frame(void *ptr,void *native,double x,double y,double width,double height) {
    DeskLetterView *web = (__bridge DeskLetterView *)ptr;
    NSView *parent = (__bridge NSView *)native;
    if (!parent || width <= 0 || height <= 0 || web.loadState < 0) {web.hidden = YES; return;}
    if (web.superview != parent) { [web removeFromSuperview]; [parent addSubview:web]; }
    NSRect frame = NSMakeRect(x,parent.isFlipped ? y : NSHeight(parent.bounds)-y-height,width,height);
    if (!NSEqualRects(frame,web.frame)) web.frame = frame;
    web.hidden = web.loadState != 1;
}
void desk_letter_release(void *ptr) {
    DeskLetterView *web = (__bridge_transfer DeskLetterView *)ptr;
    web.navigationDelegate = nil;
    [web stopLoading];
    [web removeFromSuperview];
}
