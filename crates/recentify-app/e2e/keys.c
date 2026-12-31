// E2E 테스트의 키 입력 도구. 손쉬운 사용 권한이 있는 터미널에서 실행한다.
//   keys hotkey [cmd-e]         ⌥R(cmd-e를 붙이면 ⌘E)을 시스템에 게시(전역 단축키 경로 검증)
//   keys pid <pid> <이름>...    그 프로세스에만 키를 게시. 이름: down up return tab esc cmd-c cmd-shift-c cmd-t cmd-r cmd-return cmd-v cmd-a cmd-x cmd-backspace
#include <ApplicationServices/ApplicationServices.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

static void post(pid_t pid, CGKeyCode code, CGEventFlags flags) {
    for (int down = 1; down >= 0; down--) {
        CGEventRef e = CGEventCreateKeyboardEvent(NULL, code, down);
        CGEventSetFlags(e, flags);
        if (pid) CGEventPostToPid(pid, e); else CGEventPost(kCGHIDEventTap, e);
        CFRelease(e);
        usleep(15000);
    }
}

int main(int argc, char **argv) {
    if (argc >= 2 && !strcmp(argv[1], "hotkey")) {
        // 새 프로세스가 창 서버에 처음 연결하는 시간이 측정에 섞이지 않게, 먼저 연결을 맺고 이벤트를 만들어 둔다.
        CGEventSourceFlagsState(kCGEventSourceStateHIDSystemState);
        CGEventRef warm = CGEventCreateKeyboardEvent(NULL, 32, true); CFRelease(warm);
        usleep(30000);
        struct timespec ts; clock_gettime(CLOCK_REALTIME, &ts);   // 측정용: 키를 게시하기 직전 시각
        printf("post_ns=%lld\n", (long long)ts.tv_sec * 1000000000LL + ts.tv_nsec); fflush(stdout);
        if (argc >= 3 && !strcmp(argv[2], "cmd-e")) post(0, 14, kCGEventFlagMaskCommand);
        else post(0, 15, kCGEventFlagMaskAlternate);
        return 0;
    }
    if (argc < 4 || strcmp(argv[1], "pid")) return 2;
    pid_t pid = atoi(argv[2]);
    for (int i = 3; i < argc; i++) {
        const char *k = argv[i];
        if (!strcmp(k, "down")) post(pid, 125, 0);
        else if (!strcmp(k, "up")) post(pid, 126, 0);
        else if (!strcmp(k, "return")) post(pid, 36, 0);
        else if (!strcmp(k, "tab")) post(pid, 48, 0);
        else if (!strcmp(k, "esc")) post(pid, 53, 0);
        else if (!strcmp(k, "cmd-c")) post(pid, 8, kCGEventFlagMaskCommand);
        else if (!strcmp(k, "cmd-shift-c")) post(pid, 8, kCGEventFlagMaskCommand | kCGEventFlagMaskShift);
        else if (!strcmp(k, "cmd-t")) post(pid, 17, kCGEventFlagMaskCommand);
        else if (!strcmp(k, "cmd-r")) post(pid, 15, kCGEventFlagMaskCommand);
        else if (!strcmp(k, "cmd-v")) post(pid, 9, kCGEventFlagMaskCommand);
        else if (!strcmp(k, "cmd-return")) post(pid, 36, kCGEventFlagMaskCommand);
        else if (!strcmp(k, "cmd-a")) post(pid, 0, kCGEventFlagMaskCommand);
        else if (!strcmp(k, "cmd-x")) post(pid, 7, kCGEventFlagMaskCommand);
        else if (!strcmp(k, "cmd-backspace")) post(pid, 51, kCGEventFlagMaskCommand);
        else return 2;
        usleep(60000);
    }
    return 0;
}
