#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>

// One main-thread session. Rust owns the interval from open to close, including
// the lifetime of the NUL-terminated result returned by sema_diagram_result.
@interface DeskDiagram : NSObject <NSWindowDelegate, WKNavigationDelegate, WKScriptMessageHandler>
@property(nonatomic,strong) NSWindow *window;
@property(nonatomic,strong) WKWebView *web;
@property(nonatomic,strong) NSURL *indexURL;
@property(nonatomic,strong) WKNavigation *initialLoad;
@property(nonatomic,copy) NSString *raw;
@property(nonatomic,copy) NSArray *processes;
@property(nonatomic,strong) NSData *result;
@property(nonatomic,strong) NSData *target;
@property(nonatomic) size_t limit;
@property(nonatomic) BOOL started;
@property(nonatomic) BOOL ready;
@property(nonatomic) int state;
@end

static DeskDiagram *currentDiagram;

@implementation DeskDiagram
- (void)finish:(int)state {
    if (self == currentDiagram && self.state == 0) self.state = state;
}

- (void)windowWillClose:(NSNotification *)notification {
    [self finish:2];
}

- (void)startWithTitle:(NSString *)title {
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    config.websiteDataStore = [WKWebsiteDataStore nonPersistentDataStore];
    config.preferences.javaScriptCanOpenWindowsAutomatically = NO;
    [config.userContentController addScriptMessageHandler:self name:@"sema"];

    NSRect frame = NSMakeRect(0, 0, 1160, 760);
    NSWindowStyleMask style = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
        NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable;
    self.window = [[NSWindow alloc] initWithContentRect:frame styleMask:style
                                               backing:NSBackingStoreBuffered defer:NO];
    self.window.releasedWhenClosed = NO;
    self.window.title = [@"Сёма — " stringByAppendingString:title];
    self.window.delegate = self;
    self.window.contentMinSize = NSMakeSize(600, 440);
    self.web = [[WKWebView alloc] initWithFrame:frame configuration:config];
    self.web.navigationDelegate = self;
    self.web.allowsLinkPreview = NO;
    self.window.contentView = self.web;
    [self.window center];
    [self.window makeKeyAndOrderFront:nil];
    [self.window makeFirstResponder:self.web];

    // Navigation policy alone does not cover subresources. Fail closed if
    // WebKit cannot install the local-only rules before loading the page.
    NSString *rules =
        @"[{\"trigger\":{\"url-filter\":\".*\"},\"action\":{\"type\":\"block\"}},"
         "{\"trigger\":{\"url-filter\":\"^file:\"},"
         "\"action\":{\"type\":\"ignore-previous-rules\"}},"
         "{\"trigger\":{\"url-filter\":\"^data:\"},"
         "\"action\":{\"type\":\"ignore-previous-rules\"}},"
         "{\"trigger\":{\"url-filter\":\"^blob:\"},"
         "\"action\":{\"type\":\"ignore-previous-rules\"}}]";
    [[WKContentRuleListStore defaultStore]
        compileContentRuleListForIdentifier:@"SemaDiagramOffline" encodedContentRuleList:rules
        completionHandler:^(WKContentRuleList *list, NSError *error) {
            if (self != currentDiagram || self.state != 0) return;
            if (error || !list) {
                [self finish:-1];
                return;
            }
            [self.web.configuration.userContentController addContentRuleList:list];
            self.initialLoad = [self.web loadFileURL:self.indexURL
                            allowingReadAccessToURL:self.indexURL.URLByDeletingLastPathComponent];
            if (!self.initialLoad) [self finish:-1];
        }];
}

- (void)webView:(WKWebView *)web decidePolicyForNavigationAction:(WKNavigationAction *)action
        decisionHandler:(void (^)(WKNavigationActionPolicy))reply {
    BOOL allow = !self.started && !self.state && web == self.web && action.targetFrame.isMainFrame &&
                 action.navigationType == WKNavigationTypeOther && [action.request.URL isEqual:self.indexURL];
    if (allow) self.started = YES;
    reply(allow ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}

- (void)webView:(WKWebView *)web didFinishNavigation:(WKNavigation *)nav {
    if (nav != self.initialLoad || self.state || self.ready) return;
    if (![web.URL isEqual:self.indexURL]) {
        [self finish:-1];
        return;
    }
    self.ready = YES;
    // Structured WebKit arguments keep document content out of the script.
    [web callAsyncJavaScript:@"window.semaLimit = limit; window.semaProcesses = processes; await window.semaOpen(rawString);"
                   arguments:@{@"rawString":self.raw, @"limit":@(self.limit), @"processes":self.processes} inFrame:nil
              inContentWorld:WKContentWorld.pageWorld
           completionHandler:^(__unused id value, NSError *error) {
               if (error) [self finish:-1];
           }];
    self.raw = nil;
    self.processes = nil;
}

- (void)webView:(WKWebView *)web didFailNavigation:(WKNavigation *)nav withError:(NSError *)error {
    if (nav == self.initialLoad) [self finish:-1];
}
- (void)webView:(WKWebView *)web didFailProvisionalNavigation:(WKNavigation *)nav withError:(NSError *)error {
    if (nav == self.initialLoad) [self finish:-1];
}
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)web {
    [self finish:-1];
}

- (void)userContentController:(WKUserContentController *)controller didReceiveScriptMessage:(WKScriptMessage *)message {
    if (self != currentDiagram || self.state || !self.ready || message.webView != self.web ||
        !message.frameInfo.isMainFrame || ![message.frameInfo.request.URL isEqual:self.indexURL] ||
        ![message.name isEqual:@"sema"] || ![message.body isKindOfClass:NSDictionary.class]) return;
    NSDictionary *body = message.body;
    if ([body[@"type"] isEqual:@"cancel"]) {
        [self finish:2];
    } else if ([body[@"type"] isEqual:@"save"]) {
        NSString *text = body[@"data"];
        NSData *bytes = [text isKindOfClass:NSString.class] ? [text dataUsingEncoding:NSUTF8StringEncoding] : nil;
        // Rust validates each format. An embedded NUL would truncate the C string
        // before validation and must be rejected at this boundary.
        if (!bytes.length || bytes.length > self.limit || memchr(bytes.bytes, 0, bytes.length) ||
            ![text stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet].length) {
            [self finish:-1];
            return;
        }
        id target = body[@"target"];
        if (target && target != NSNull.null) {
            NSMutableData *identifier = [target isKindOfClass:NSString.class]
                ? [[target dataUsingEncoding:NSUTF8StringEncoding] mutableCopy] : nil;
            if (!identifier.length || memchr(identifier.bytes, 0, identifier.length)) {
                [self finish:-1];
                return;
            }
            [identifier appendBytes:"" length:1];
            self.target = identifier;
        }
        NSMutableData *terminated = [bytes mutableCopy];
        [terminated appendBytes:"" length:1];
        self.result = terminated;
        [self finish:1];
    }
}
@end

int sema_diagram_open_linked(const char *index_path, const char *raw, size_t limit,
                             const char *title, const char *processes_json) {
    if (currentDiagram || !index_path || !raw || !title) return 0;
    NSString *path = [NSString stringWithUTF8String:index_path];
    NSString *document = [NSString stringWithUTF8String:raw];
    NSString *editor = [[NSString stringWithUTF8String:title]
        stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if (!document || !path.isAbsolutePath || !editor.length) return 0;
    NSArray *processes = @[];
    if (processes_json) {
        NSData *bytes = [NSData dataWithBytes:processes_json length:strlen(processes_json)];
        processes = [NSJSONSerialization JSONObjectWithData:bytes options:0 error:nil];
        if (![processes isKindOfClass:NSArray.class]) return 0;
    }
    NSURL *url = [NSURL fileURLWithPath:path isDirectory:NO].URLByResolvingSymlinksInPath;
    NSNumber *regular = nil;
    if (![url.lastPathComponent isEqual:@"index.html"] ||
        ![url getResourceValue:&regular forKey:NSURLIsRegularFileKey error:nil] ||
        !regular.boolValue || ![NSFileManager.defaultManager isReadableFileAtPath:url.path]) return 0;
    currentDiagram = [DeskDiagram new];
    currentDiagram.indexURL = url;
    currentDiagram.raw = document;
    currentDiagram.processes = processes;
    currentDiagram.limit = limit;
    [currentDiagram startWithTitle:editor];
    return 1;
}

int sema_diagram_open(const char *index_path, const char *raw, size_t limit, const char *title) {
    return sema_diagram_open_linked(index_path, raw, limit, title, NULL);
}

// A linked call has already committed the previous model. Rust resolves the
// destination from the authorised document before handing us its new catalog.
int sema_diagram_switch_bpmn(const char *raw, size_t limit, const char *processes_json) {
    DeskDiagram *session = currentDiagram;
    if (!session || session.state != 1 || !session.target || !session.ready ||
        !session.window.isVisible || !raw || !processes_json ||
        ![session.indexURL.URLByDeletingLastPathComponent.lastPathComponent isEqual:@"bpmn"]) return 0;
    NSString *document = [NSString stringWithUTF8String:raw];
    NSData *bytes = [NSData dataWithBytes:processes_json length:strlen(processes_json)];
    NSArray *catalog = [NSJSONSerialization JSONObjectWithData:bytes options:0 error:nil];
    if (!document || ![catalog isKindOfClass:NSArray.class]) return 0;
    session.result = nil;
    session.target = nil;
    session.limit = limit;
    session.state = 0;
    [session.web callAsyncJavaScript:@"return await window.semaSwitchBpmn(rawString,limit,processes);"
        arguments:@{@"rawString":document, @"limit":@(limit), @"processes":catalog}
        inFrame:nil inContentWorld:WKContentWorld.pageWorld
        completionHandler:^(id value, NSError *error) {
            if (error || ![value isEqual:@YES]) [session finish:-1];
        }];
    return 1;
}

int sema_diagram_poll(void) {
    return currentDiagram ? currentDiagram.state : -1;
}

const char *sema_diagram_result(void) {
    return currentDiagram.result.bytes;
}

const char *sema_diagram_target(void) {
    return currentDiagram.target.bytes;
}

void sema_diagram_close(void) {
    DeskDiagram *session = currentDiagram;
    currentDiagram = nil;
    session.window.delegate = nil;
    session.web.navigationDelegate = nil;
    [session.web.configuration.userContentController removeScriptMessageHandlerForName:@"sema"];
    [session.web stopLoading];
    [session.window close];
}
