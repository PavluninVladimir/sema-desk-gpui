#import <LocalAuthentication/LocalAuthentication.h>
#import <Foundation/Foundation.h>

// Called on a worker only. Each copy gets a fresh context and a bounded wait.
static int confirmCopy(LAContext *context, NSString *reason, int64_t timeout) {
    if (!context || !reason.length || [NSThread isMainThread]) return -1;
    LAPolicy policy = LAPolicyDeviceOwnerAuthentication;
    if (![context canEvaluatePolicy:policy error:NULL]) return -1;
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    __block BOOL granted = NO;
    [context evaluatePolicy:policy localizedReason:reason reply:^(BOOL success, NSError *error) {
        granted = success && error == nil;
        dispatch_semaphore_signal(done);
    }];
    long expired = dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, timeout));
    [context invalidate];
    return expired ? -1 : (granted ? 1 : 0);
}

int sema_confirm_vault_copy(const char *reason) {
    @autoreleasepool {
        if (!reason) return -1;
        return confirmCopy([LAContext new], [NSString stringWithUTF8String:reason], 60LL * NSEC_PER_SEC);
    }
}
