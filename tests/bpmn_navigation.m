#import "../src/diagram_window.m"
#import <assert.h>
#undef assert
#define assert(x) do { if (!(x)) { NSLog(@"Failed at line %d",__LINE__); exit(1); } } while(0)

static void pump(double seconds) {
    NSDate *end=[NSDate dateWithTimeIntervalSinceNow:seconds];
    while ([end timeIntervalSinceNow]>0) {
        @autoreleasepool {
            NSEvent *event=[NSApp nextEventMatchingMask:NSEventMaskAny untilDate:[NSDate dateWithTimeIntervalSinceNow:.01] inMode:NSDefaultRunLoopMode dequeue:YES];
            if (event) [NSApp sendEvent:event];
        }
    }
}

static id readDOM(NSString *script) {
    __block id answer=nil;
    __block BOOL done=NO;
    [currentDiagram.web evaluateJavaScript:script completionHandler:^(id value, NSError *error){
        if(error) NSLog(@"DOM error: %@",error);
        answer=value; done=YES;
    }];
    for (int i=0;i<100&&!done;i++) pump(.02);
    return answer;
}

// Local WKWebView integration test. Pass the built bpmn/index.html as argv[1].
static void waitFor(NSString *condition) {
    for(int i=0;i<120;i++){
        if([readDOM(condition) isEqual:@YES]) return;
        pump(.05);
    }
    NSLog(@"Timeout %@, state %d, status %@",condition,sema_diagram_poll(),readDOM(@"document.getElementById('status').textContent"));
    exit(1);
}
static void waitForTarget(const char *target){
    for(int i=0;i<120&&!sema_diagram_poll();i++)pump(.05);
    assert(sema_diagram_poll()==1 && sema_diagram_target() && !strcmp(sema_diagram_target(),target));
}
int main(int argc,const char **argv){
    @autoreleasepool {
        assert(argc==2);
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [NSApp finishLaunching];
        const char *parent="<definitions xmlns=\"http://www.omg.org/spec/BPMN/20100524/MODEL\" targetNamespace=\"urn:test\"><process id=\"Parent\"><task id=\"Task\"/></process></definitions>";
        const char *child="<definitions xmlns=\"http://www.omg.org/spec/BPMN/20100524/MODEL\" targetNamespace=\"urn:test\"><process id=\"Child\"><task id=\"ChildTask\"/></process></definitions>";
        const char *catalog="[{\"key\":\"sema_PAGE_Child\",\"name\":\"Подпроцесс\"}]";
        assert(sema_diagram_open_linked(argv[1],parent,131072,"BPMN",catalog));
        NSWindow *window=currentDiagram.window;
        WKWebView *web=currentDiagram.web;
        NSInteger number=window.windowNumber;
        NSRect frame=window.frame;
        waitFor(@"!!document.querySelector('[data-element-id=Task]') && !document.getElementById('save').disabled");
        for (int pass=0; pass<2; pass++){
            if (!pass) {
                readDOM(@"document.getElementById('call').click(); document.getElementById('processApply').click()");
            } else {
                readDOM(@"document.querySelector('.callJump').click()");
            }
            if (!pass) readDOM(@"document.getElementById('openProcess').click()");
            waitForTarget("sema_PAGE_Child");
            NSString *saved=[NSString stringWithUTF8String:sema_diagram_result()];
            assert([saved containsString:@"sema_PAGE_Child"]);
            assert(sema_diagram_switch_bpmn(child,131072,"[{\"key\":\"sema_HOME_Parent\",\"back\":true,\"title\":\"Основной\"}]"));
            waitFor(@"!!document.querySelector('[data-element-id=ChildTask]') && !document.getElementById('backProcess').hidden");
            assert(currentDiagram.window==window && currentDiagram.web==web && window.visible);
            readDOM(@"document.getElementById('backProcess').click()");
            waitForTarget("sema_HOME_Parent");
            assert(strstr(sema_diagram_result(),"ChildTask"));
            assert(sema_diagram_switch_bpmn(saved.UTF8String,131072,catalog));
            waitFor(@"document.querySelectorAll('.callJump').length===1 && document.getElementById('backProcess').hidden && document.querySelectorAll('#processPicker').length===1");
            assert(currentDiagram.window==window && currentDiagram.web==web && window.visible);
            assert(window.windowNumber==number && NSEqualRects(window.frame,frame));
        }
        NSLog(@"PASS: same window %ld, frame and WKWebView",(long)number);
        sema_diagram_close();
    }
}
