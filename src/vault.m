#import <AppKit/AppKit.h>
#import <LocalAuthentication/LocalAuthentication.h>
#import <sys/socket.h>
#import <unistd.h>

// Обработчики исполняются на главной очереди. Закрытие сокета отменяет запрос.
@interface SemaVaultChannel : NSObject
@property(nonatomic) int fd;
@property(nonatomic,strong) dispatch_source_t source;
@property(nonatomic,strong) NSMutableData *pending;
@property(nonatomic,strong) LAContext *auth;
@property(nonatomic,strong) NSMutableArray *observers;
@property(nonatomic) BOOL closed;
@end

static BOOL validField(id v) {
    if (![v isKindOfClass:NSString.class] || ![v length] || [v length]>192) return NO;
    NSCharacterSet *safe = [NSCharacterSet characterSetWithCharactersInString:@"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_.:@[]+/="];
    return [v rangeOfCharacterFromSet:safe.invertedSet].location == NSNotFound;
}

@implementation SemaVaultChannel
- (void)finish {
    if (self.closed) return;
    self.closed=YES;
    [self.auth invalidate]; self.auth=nil;
    for (id ob in self.observers) [NSWorkspace.sharedWorkspace.notificationCenter removeObserver:ob];
    [self.observers removeAllObjects];
    if (self.source) {dispatch_source_cancel(self.source);self.source=nil;}
}
- (void)sendLine:(NSString *)line {
    if (self.closed) return;
    NSData *buf=[[line stringByAppendingString:@"\n"] dataUsingEncoding:NSUTF8StringEncoding];
    ssize_t n=send(self.fd,buf.bytes,buf.length,MSG_DONTWAIT);
    if (n!=(ssize_t)buf.length) [self finish];
}
- (void)lock {
    [self.auth invalidate]; self.auth=nil;
    [self.pending setLength:0];
    [self sendLine:@"lock"];
}
- (LAContext *)newContext { return [LAContext new]; }
- (BOOL)foreground {return NSApp.isActive;}
- (void)ask:(NSDictionary *)q {
    if (self.closed) return;
    if (![q isKindOfClass:NSDictionary.class]) { [self lock]; return; }
    for (NSString *key in @[@"id",@"host",@"address",@"user",@"unit",@"space",@"fingerprint"]) {
        if (!validField(q[key])) { [self lock]; return; }
    }
    if (![q[@"action"] isEqual:@"restart-service"] || self.auth || ![self foreground]) {
        [self lock]; return;
    }
    LAContext *auth=[self newContext];
    auth.localizedCancelTitle=@"Отменить";
    auth.localizedFallbackTitle=@"";
    auth.touchIDAuthenticationAllowableReuseDuration=0;
    if (![auth canEvaluatePolicy:LAPolicyDeviceOwnerAuthenticationWithBiometrics error:NULL]) {
        [self sendLine:[@"deny " stringByAppendingString:q[@"id"]]]; return;
    }
    NSString *reason=[NSString stringWithFormat:@"Перезапустить %@ на %@ (%@@%@) в пространстве %@? Работа службы ненадолго прервётся. Отпечаток сервера %@",q[@"unit"],q[@"host"],q[@"user"],q[@"address"],q[@"space"],q[@"fingerprint"]];
    self.auth=auth;
    __weak SemaVaultChannel *weak=self;
    [auth evaluatePolicy:LAPolicyDeviceOwnerAuthenticationWithBiometrics localizedReason:reason reply:^(BOOL ok,NSError *error){
        dispatch_async(dispatch_get_main_queue(), ^{
            SemaVaultChannel *channel=weak;
            if (!channel || channel.auth!=auth) return;
            channel.auth=nil;
            [channel sendLine:[(ok && !error ? @"allow " : @"deny ") stringByAppendingString:q[@"id"]]];
            [auth invalidate];
        });
    }];
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW,55*NSEC_PER_SEC),dispatch_get_main_queue(),^{
        if (weak.auth==auth) [weak lock];
    });
}
- (void)readReady {
    unsigned char buf[4096];
    ssize_t n=recv(self.fd,buf,sizeof buf,MSG_DONTWAIT);
    if (n<0 && (errno==EAGAIN||errno==EINTR)) return;
    if (n<=0 || self.pending.length+n>sizeof buf) { [self finish]; return; }
    [self.pending appendBytes:buf length:n];
    if (buf[n-1]!='\n') return;
    id q=[NSJSONSerialization JSONObjectWithData:self.pending options:0 error:NULL];
    [self.pending setLength:0];
    [self ask:q];
}
@end

// Rust передаёт владение одним дескриптором.
void sema_vault_watch(int fd) {
    int yes=1;
    if (setsockopt(fd,SOL_SOCKET,SO_NOSIGPIPE,&yes,sizeof(yes))) {close(fd);return;}
    dispatch_async(dispatch_get_main_queue(), ^{
        SemaVaultChannel *channel=[SemaVaultChannel new];
        channel.fd=fd;
        channel.pending=[NSMutableData data];
        channel.observers=[NSMutableArray array];
        __weak SemaVaultChannel *weak=channel;
        for (NSString *event in @[NSWorkspaceWillSleepNotification,NSWorkspaceSessionDidResignActiveNotification,NSWorkspaceScreensDidSleepNotification]) {
            id ob=[NSWorkspace.sharedWorkspace.notificationCenter addObserverForName:event object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *note){ [weak lock]; }];
            [channel.observers addObject:ob];
        }
        channel.source=dispatch_source_create(DISPATCH_SOURCE_TYPE_READ,fd,0,dispatch_get_main_queue());
        dispatch_source_set_event_handler(channel.source,^{ [channel readReady]; });
        dispatch_source_set_cancel_handler(channel.source,^{ close(fd); });
        dispatch_resume(channel.source);
    });
}
