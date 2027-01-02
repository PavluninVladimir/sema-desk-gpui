#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <QuartzCore/QuartzCore.h>

// WebKit is an AppKit subview above the GPUI surface. Exclude only the
// floating panel, leaving the rest of the document interactive.
@interface DeskLetterClip : NSView
@property(nonatomic) NSRect panel;
@property(nonatomic) NSSize maskedSize;
@end
@implementation DeskLetterClip
- (NSView *)hitTest:(NSPoint)p {
    if (NSPointInRect([self convertPoint:p fromView:self.superview],self.panel)) return nil;
    return [super hitTest:p];
}
- (void)excludePanel:(NSRect)rect {
    if (NSEqualRects(self.panel,rect) && NSEqualSizes(self.maskedSize,self.bounds.size)) return;
    self.panel=rect;
    self.maskedSize=self.bounds.size;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    if (!NSIntersectsRect(self.bounds,rect)) {
        self.layer.mask=nil;
    } else {
        CAShapeLayer *mask=[CAShapeLayer layer];
        mask.frame=self.bounds;
        mask.fillRule=kCAFillRuleEvenOdd;
        CGMutablePathRef path=CGPathCreateMutable();
        CGPathAddRect(path,NULL,self.bounds);
        CGPathAddRoundedRect(path,NULL,rect,15,15);
        mask.path=path;
        CGPathRelease(path);
        self.layer.mask=mask;
    }
    [CATransaction commit];
}
@end

// Only the initial, locally constructed document may navigate. The server
// turns links into inert fragments so WebKit never sees a remote resource.
@interface DeskLetterView : WKWebView <WKNavigationDelegate>
@property(nonatomic) NSInteger loadState;
@property(nonatomic) NSUInteger revision;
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
    // Inspect only the sanitised DOM in an isolated client world. Never interpolate
    // sender text. Read geometry in batches before applying any layout changes.
    // Re-measure after swapping inline images or resizing the reading pane.
    NSString *fitLetter =
        @"(() => {\n"
        @"  function fitLetter() {\n"
        @"    if (!document.body) return;\n"
        @"    // Undo earlier changes before measuring a wider pane.\n"
        @"    for (const el of document.querySelectorAll('[data-fit-row],[data-fit-width]')) {\n"
        @"      el.removeAttribute('data-fit-row');\n"
        @"      el.removeAttribute('data-fit-width');\n"
        @"    }\n"
        @"    // A repaired inner table may still be constrained by an outer column.\n"
        @"    for (let pass = 0; pass < 3; pass++) {\n"
        @"      const rows = new Set(), blocks = new Set();\n"
        @"      for (const el of document.querySelectorAll('td,th,span,p,a,div')) {\n"
        @"        if (el.hasAttribute('data-desk-alt')) continue;\n"
        @"        const box = el.getBoundingClientRect();\n"
        @"        if (!box.width || box.width > 110 || box.height < 25) continue;\n"
        @"        const size = parseFloat(getComputedStyle(el).fontSize);\n"
        @"        if (size < 8 || box.width >= size * 2.7 || box.height < size * 2.4) continue;\n"
        @"        const text = [...el.childNodes].filter(n => n.nodeType === 3).map(n => n.textContent).join('').trim();\n"
        @"        if (text.length < 4) continue;\n"
        @"        for (let parent = el; parent && parent !== document.body; parent = parent.parentElement) {\n"
        @"          if (parent.tagName === 'TR' && parent.children.length > 1 && !parent.hasAttribute('data-fit-row')) {\n"
        @"            rows.add(parent);\n"
        @"            break;\n"
        @"          }\n"
        @"          if (['TABLE','DIV','A'].includes(parent.tagName)) blocks.add(parent);\n"
        @"        }\n"
        @"      }\n"
        @"      if (!rows.size && !blocks.size) break;\n"
        @"      for (const row of rows) row.setAttribute('data-fit-row', '');\n"
        @"      for (const block of blocks) block.setAttribute('data-fit-width', '');\n"
        @"    }\n"
        @"  }\n"
        @"  function prepareLetter()\n"
        @"  {\n"
        @"    const cramped = [];\n"
        @"    for (const el of document.querySelectorAll('td,p,span,div,strong,b,a,h1,h2,h3')) {\n"
        @"      if (![...el.childNodes].some(n => n.nodeType === 3 && n.textContent.trim().length > 3)) continue;\n"
        @"      const style = getComputedStyle(el), size = parseFloat(style.fontSize);\n"
        @"      if (size >= 10 && parseFloat(style.lineHeight) < size) cramped.push(el);\n"
        @"    }\n"
        @"    for (const el of cramped) el.style.setProperty('line-height', '1.25', 'important');\n"
        @"    fitLetter();\n"
        @"  }\n"
        @"  prepareLetter();\n"
        @"  let width = innerWidth;\n"
        @"  addEventListener('resize', () => {\n"
        @"    if (width === innerWidth) return;\n"
        @"    width = innerWidth;\n"
        @"    fitLetter();\n"
        @"  });\n"
        @"  new MutationObserver(prepareLetter).observe(document.body, {childList:true});\n"
        @"})();\n";
    WKUserScript *layout = [[WKUserScript alloc] initWithSource:fitLetter
        injectionTime:WKUserScriptInjectionTimeAtDocumentEnd forMainFrameOnly:YES
        inContentWorld:WKContentWorld.defaultClientWorld];
    [config.userContentController addUserScript:layout];
    DeskLetterView *web = [[DeskLetterView alloc] initWithFrame:NSMakeRect(0,0,320,240) configuration:config];
    web.navigationDelegate = web;
    web.wantsLayer = YES;
    web.layer.cornerRadius = 9;
    web.layer.masksToBounds = YES;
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
        @"body{margin:0;padding:14px 16px 24px;min-width:0}*{box-sizing:border-box}"
        @"img{max-width:100%!important;height:auto!important;vertical-align:middle;object-fit:contain}"
        // A percentage alone is indefinite while WebKit sizes table columns.
        @"[data-desk-alt]{display:inline-block;max-width:100%;overflow:hidden;white-space:nowrap;text-overflow:ellipsis;vertical-align:middle;font-size:.85em;color:#686d75}"
        @":is(td,th) [data-desk-alt]{max-width:min(32vw,14em);margin-inline:3px}"
        // A 100%-wide sibling can leave a zero-width cell. Bound the
        // standalone logo against the viewport while WebKit sizes the row.
        @"tr:has(>td[style*='width:100%;'])>td:not([style*='width:100%;']):not(:has(table)) img:only-child{max-width:min(32vw,160px)!important}"
        @"table{max-width:100%!important;border-spacing:0;table-layout:auto}"
        @"td,th{overflow-wrap:anywhere;white-space:normal;vertical-align:top}"
        @"div,section,figure,article,header,footer,p,center,pre,blockquote{max-width:100%!important}"
        @"table[role=presentation]{border-collapse:collapse}"
        // Preserve the flow of small aligned tables (mail actions, badges).
        // Contain floats inside the block and let narrow action rows wrap.
        @"div:has(>table[style*='float:']),section:has(>table[style*='float:']){display:flow-root}"
        @"div,section,td,span,p,center{flex-wrap:wrap}"
        @"a,table{max-width:100%}"
        // Center the whole newsletter panel, not just the text in it.
        // Explicit margins in the message still win over these defaults.
        @":where(center,[align=center],[style*='text-align:center;'])>:where(table,div,section,article){margin-inline:auto}"
        // Fallback for centered, fixed-size newsletter cards whose author
        // supplied gutters only through Outlook-specific layout. The
        // zero-specificity rule yields to the original padding and classes.
        @":where(:is(center,[align=center],[style*='text-align:center;'])>table[style*='width:min('][style*='background-color:']:is([cellpadding='0'],:not([cellpadding]))>tbody>tr>td:only-child:not(:has(table)):has(p,h1,h2,h3,strong,img,[aria-hidden=true])){padding:clamp(10px,4%,20px)}"
        // Desktop newsletter columns often retain the original width on a
        // nested table even when its neighbouring image was suppressed.
        @"tr[data-desk-columns]>td:only-child,tr[data-desk-columns]>td:only-child :is(table,div){width:100%!important;max-width:100%!important}"
        @"tr[data-desk-columns] :is(h1,h2,h3,h4,p,span,div){-webkit-hyphens:auto;hyphens:auto;text-wrap:pretty}"
        @"tr[data-desk-columns] :is(h1,h2,h3,h4){text-wrap:balance}"
        @"@media(min-width:621px){tr[data-desk-columns]>td:not(:only-child) :is(h1,h2,h3){font-size:1.25rem}}"
        @"@media(max-width:620px){"
        @"tr[data-desk-columns],tr[data-desk-columns]>td{display:block!important;width:100%!important;max-width:100%!important}"
        @"tr[data-desk-columns]>td :is(table,div){width:100%!important;max-width:100%!important}"
        @"tr[data-desk-columns]>td+td{padding-top:10px}"
        @"tr[data-desk-columns]>td img:only-child{display:block!important;margin-inline:auto!important}"
        @"}"
        @"table:not([role]) th{background:#f2f4f8}"
        @"@media(max-width:480px){body{padding:10px}blockquote{padding-left:.6em}}"
        @"p{margin:0 0 .85em}p:last-child{margin-bottom:0}h1,h2,h3,h4{line-height:1.24;margin:.6em 0 .42em}"
        @"a[href]{color:#1f51c7;text-decoration:underline;cursor:pointer}pre{white-space:pre-wrap}"
        @"blockquote{border-left:3px solid #dfe4ea;margin:1em 0;padding-left:1em;color:#484d57}"
        // Keep fixed mailing wrappers, spacer paragraphs and buttons within the reading pane.
        @"div[style*=\"width:\"][style*=\"px;\"]:has(>table){width:auto!important}"
        @"td[style*=\"display:block\"]>a[style*=\"display:block\"][style*=\"padding:\"]{min-width:min(8em,75vw)}"
        @"@media(max-width:620px){[data-desk-alt]{max-width:min(16vw,8em)!important}}"
        @"[data-fit-width]{width:100%!important;max-width:100%!important}"
        @"tr[data-fit-row]{display:flex!important;flex-wrap:wrap!important;align-items:center}"
        @"tr[data-fit-row]>td,tr[data-fit-row]>th{display:block!important;flex:1 1 auto;width:auto!important;max-width:100%!important;min-width:min(7em,100%)}"
        @"p[style*=\"font-size:1px\"][style*=\"width:\"]{width:auto!important}"
        @"body [data-desk-alt]{white-space:nowrap!important;overflow:hidden!important;text-overflow:ellipsis!important;line-height:1.3!important;max-height:1.4em!important}"
        @"a:has(>table[style*=\"width:100%\"]){display:block!important;max-width:100%!important}"
        @"a>table[style*=\"width:100%\"][style*=\"padding:\"]{box-sizing:border-box!important;table-layout:fixed!important}"
        @"@media(max-width:620px){tr:has(>th+th):has(>th>table)>th{display:block!important;width:100%!important}}"
        @"body>:first-child{margin-top:0}</style></head><body>";
    web.revision++;
    web.loadState = 0;
    web.hidden = YES;
    web.documentLoad = [web loadHTMLString:[[head stringByAppendingString:fragment] stringByAppendingString:@"</body></html>"] baseURL:nil];
    if (!web.documentLoad) web.loadState = -1;
}
// Only for another snapshot of the same letter. Keep the existing document,
// its CSP and its scroll position. Never evaluate mail content as code.
void desk_letter_update(void *ptr, const uint8_t *bytes, size_t count) {
    DeskLetterView *web = (__bridge DeskLetterView *)ptr;
    if (web.loadState != 1) { desk_letter_load(ptr,bytes,count); return; }
    NSString *fragment = [[NSString alloc] initWithBytes:bytes length:count encoding:NSUTF8StringEncoding];
    if (!fragment) return;
    NSUInteger revision = ++web.revision;
    [web callAsyncJavaScript:@"const token=Symbol();window.deskPendingSwap=token;"
        @"const range=document.createRange();range.selectNodeContents(document.body);"
        @"const next=range.createContextualFragment(fragment);"
        @"await Promise.all(Array.from(next.querySelectorAll('img'),i=>i.decode().catch(()=>{})));"
        @"if(window.deskPendingSwap!==token)return;"
        @"const y=window.scrollY,x=window.scrollX;document.body.replaceChildren(next);window.scrollTo(x,y);"
        arguments:@{@"fragment":fragment} inFrame:nil inContentWorld:WKContentWorld.defaultClientWorld
        completionHandler:^(id result, NSError *error) {
            if (error && web.revision == revision && web.navigationDelegate)
                desk_letter_load((__bridge void *)web, (const uint8_t *)fragment.UTF8String,
                                 [fragment lengthOfBytesUsingEncoding:NSUTF8StringEncoding]);
        }];
}
int desk_letter_state(void *ptr) {
    return (int)((__bridge DeskLetterView *)ptr).loadState;
}
void desk_letter_frame(void *ptr,void *native,double x,double y,double width,double height,double dx,double dy,double fullWidth,double fullHeight,const double *panel) {
    DeskLetterView *web = (__bridge DeskLetterView *)ptr;
    NSView *parent = (__bridge NSView *)native;
    if (!parent || width <= 0 || height <= 0 || web.loadState < 0) {web.superview.hidden = YES; web.hidden = YES; return;}
    // Clip the viewport without resizing the HTML document while its parent scrolls.
    DeskLetterClip *clip = (DeskLetterClip *)web.superview;
    if (!clip) {
        clip = [[DeskLetterClip alloc] initWithFrame:NSZeroRect];
        clip.wantsLayer = YES;
        clip.layer.masksToBounds = YES;
        [clip addSubview:web];
    }
    if (clip.superview != parent) { [clip removeFromSuperview]; [parent addSubview:clip]; }
    NSRect frame = NSMakeRect(x,parent.isFlipped ? y : NSHeight(parent.bounds)-y-height,width,height);
    if (!NSEqualRects(frame,clip.frame)) clip.frame = frame;
    NSRect hole=NSZeroRect;
    if (panel && panel[2]>0 && panel[3]>0) {
        hole=NSMakeRect(panel[0]-x,height-(panel[1]-y)-panel[3],panel[2],panel[3]);
    }
    [clip excludePanel:hole];
    NSRect page = NSMakeRect(-dx,height-fullHeight+dy,fullWidth,fullHeight);
    if (!NSEqualRects(page,web.frame)) web.frame = page;
    clip.hidden = web.hidden = web.loadState != 1;
}
void desk_letter_release(void *ptr) {
    DeskLetterView *web = (__bridge_transfer DeskLetterView *)ptr;
    web.navigationDelegate = nil;
    [web stopLoading];
    [web.superview removeFromSuperview];
    [web removeFromSuperview];
}
