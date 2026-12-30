// clang -fobjc-arc -fblocks -framework LocalAuthentication -framework Foundation tests/vault_presence.m -o /tmp/test-presence
#import "../src/vault_presence.m"
@interface FakePresence : NSObject
@property int mode;
@property BOOL revoked;
@end
@implementation FakePresence
- (BOOL)canEvaluatePolicy:(LAPolicy)policy error:(NSError **)error {
    return self.mode != -1 && policy == LAPolicyDeviceOwnerAuthentication;
}
- (void)evaluatePolicy:(LAPolicy)policy localizedReason:(NSString *)reason reply:(void (^)(BOOL, NSError *))reply {
    if (self.mode != -2) reply(self.mode == 1, nil);
}
- (void)invalidate { self.revoked = YES; }
@end
int main(void) {
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_DEFAULT, 0), ^{
        @autoreleasepool {
            for (int mode = -2; mode <= 1; mode++) {
                FakePresence *fake = [FakePresence new];
                fake.mode = mode;
                int result = confirmCopy((LAContext *)fake, @"Тестовая запись", NSEC_PER_MSEC);
                assert(result == (mode < 0 ? -1 : mode));
                assert(fake.revoked == (mode != -1));
            }
        }
        dispatch_semaphore_signal(done);
    });
    return dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 5LL*NSEC_PER_SEC)) != 0;
}
