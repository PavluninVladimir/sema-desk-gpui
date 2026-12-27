#import "../src/vault.m"
#import <assert.h>

@interface TestContext : LAContext
@property BOOL available;
@property(copy) void (^reply)(BOOL,NSError *);
@end
@implementation TestContext
- (BOOL)canEvaluatePolicy:(LAPolicy)policy error:(NSError **)error {
    assert(policy==LAPolicyDeviceOwnerAuthenticationWithBiometrics);
    return self.available;
}
- (void)evaluatePolicy:(LAPolicy)policy localizedReason:(NSString *)reason reply:(void (^)(BOOL,NSError *))reply {
    assert(policy==LAPolicyDeviceOwnerAuthenticationWithBiometrics);
    for (NSString *s in @[@"demo.service",@"demo-host",@"fixture",@"прервётся"]) assert([reason containsString:s]);
    self.reply=reply;
}
@end

@interface TestChannel : SemaVaultChannel
@property(strong) TestContext *test;
@property(strong) NSMutableArray *lines;
@end
@implementation TestChannel
- (BOOL)foreground {return YES;}
- (LAContext *)newContext {return self.test;}
- (void)sendLine:(NSString *)line { [self.lines addObject:line]; }
@end

int main(void) {
    @autoreleasepool {
        TestChannel *ch=[TestChannel new];
        ch.lines=[NSMutableArray array];
        NSDictionary *q=@{@"id":@"once",@"host":@"demo-host",@"address":@"127.0.0.1:22",@"user":@"fixture",@"space":@"demo",@"unit":@"demo.service",@"action":@"restart-service",@"fingerprint":@"SHA256:test"};
        ch.test=[TestContext new];
        [ch ask:q];
        assert([ch.lines.lastObject isEqual:@"deny once"]);
        for (int i=0;i<3;i++) {
            TestContext *test=[TestContext new];
            test.available=YES;
            ch.test=test;
            [ch ask:q];
            assert(test.reply!=nil);
            if (i==2) [ch lock];
            test.reply(i!=0,i==0?[NSError errorWithDomain:LAErrorDomain code:LAErrorUserCancel userInfo:nil]:nil);
            test.reply=nil;
            [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.03]];
        }
        NSArray *expected=@[@"deny once",@"deny once",@"allow once",@"lock"];
        assert([ch.lines isEqual:expected]);
        [ch ask:@{@"action":@"other"}];
        assert(ch.lines.count==5&&[ch.lines.lastObject isEqual:@"lock"]);
        puts("Unavailable, cancel, approval, lock during approval, invalid input: OK");
    }
    return 0;
}
