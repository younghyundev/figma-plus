// Failing checks end a standalone test with a message and exit status 1.
// abort(), a failed assert() or an uncaught exception would instead bring up
// the crash reporter on the screen of whoever runs the tests. Import after
// the system headers, and call fp_test_exit_quietly first in main.
#import <Foundation/Foundation.h>
#import <signal.h>
#import <unistd.h>

// Unused where a test checks with NSCAssert, which raises instead.
__attribute__((unused)) static void fp_test_failed(const char *file, int line, const char *check) {
    fprintf(stderr,"%s:%d: check failed: %s\n",file,line,check);
    fflush(stderr);
    _exit(1);
}
#undef assert
#define assert(e) ((e) ? (void)0 : fp_test_failed(__FILE_NAME__,__LINE__,#e))

static void fp_test_uncaught(NSException *exception) {
    fprintf(stderr,"uncaught %s: %s\n",exception.name.UTF8String,exception.reason.UTF8String);
    fflush(stderr);
    _exit(1);
}

static void fp_test_signal(int number) {
    static const char message[]="test stopped by a fatal signal\n";
    write(STDERR_FILENO,message,sizeof message-1);
    _exit(1);
}

static void fp_test_exit_quietly(void) {
    NSSetUncaughtExceptionHandler(fp_test_uncaught);
    const int fatal[]={SIGABRT,SIGSEGV,SIGBUS,SIGILL,SIGFPE,SIGTRAP};
    for (size_t i=0;i<sizeof fatal/sizeof fatal[0];i++) signal(fatal[i],fp_test_signal);
}
