// A test executable mounted in place of each real client. It reports only
// pass/fail, never environment values, tokens or the user's file names.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <ifaddrs.h>
#include <linux/capability.h>
#include <net/if.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/syscall.h>
#include <sys/un.h>
#include <unistd.h>

#define CHECK(condition) do { if (!(condition)) return __LINE__; } while (0)

int main(int argc, char **argv) {
    int bridge = !strcmp(argv[0], "/aci-mcp");
    int provider = !bridge && strcmp(argv[0], "/aci-cli");
    if (bridge) {
        CHECK(argc == 3 && !strcmp(argv[1], "--token-file") && !strcmp(argv[2], "/grant"));
    } else {
        CHECK(argc == 2 && !strcmp(argv[1], provider ? "--desktop-pipe" : "list"));
        CHECK(access("/grant", F_OK) == -1 && errno == ENOENT);
        CHECK(access("/aci-mcp", F_OK) == -1 && errno == ENOENT);
    }
    CHECK(!getenv("HOME") && !getenv("ACI_TOKEN") && !getenv("WAYLAND_DISPLAY"));
    CHECK(!getenv("DBUS_SESSION_BUS_ADDRESS") && !getenv("TANDEM_TEST_CANARY"));
    CHECK(getenv("ACI_TRANSPORT") && !strcmp(getenv("ACI_TRANSPORT"), "uds"));
    for (int i = 3; i < 256; ++i)
        CHECK(fcntl(i, F_GETFD) < 0 && errno == EBADF);
    const char *hidden[] = {"/etc", "/run", "/proc", "/root",
                            "/bin", "/usr", "/r/aci/sibling", "/r/manager"};
    for (unsigned int i = 0; i < sizeof(hidden) / sizeof(*hidden); ++i)
        CHECK(access(hidden[i], F_OK) == -1 && errno == ENOENT);
    if (!provider) {
        CHECK(access("/home", F_OK) == -1 && errno == ENOENT);
        CHECK(access("/tmp", F_OK) == -1 && errno == ENOENT);
    } else {
        char sibling[4096];
        const char *base = strrchr(argv[0],'/');
        CHECK(base && !strcmp(base,"/tandem-windows"));
        int n = snprintf(sibling, sizeof sibling, "%.*s/CANARY", (int)(base-argv[0]), argv[0]);
        CHECK(n > 0 && n < (int)sizeof sibling);
        CHECK(access(sibling, F_OK) == -1 && errno == ENOENT);
    }
    const char *readonly[] = {"/", argv[0], "/r/aci/manager.sock"};
    for (unsigned int i = 0; i < sizeof(readonly) / sizeof(*readonly); ++i) {
        struct statvfs mount;
        CHECK(statvfs(readonly[i], &mount) == 0 && (mount.f_flag & ST_RDONLY));
    }
    struct stat st;
    if (bridge) {
        struct statvfs grant;
        CHECK(!statvfs("/grant",&grant) && (grant.f_flag & ST_RDONLY));
        CHECK(!stat("/grant", &st) && (st.st_mode & 0777) == 0400);
        CHECK(open("/grant", O_WRONLY) == -1 && (errno == EROFS || errno == EACCES));
    }
    CHECK(!stat("/r/aci", &st) && (st.st_mode & 0777) == 0700);
    CHECK(!stat("/r/aci/manager.sock", &st) && S_ISSOCK(st.st_mode) && (st.st_mode & 0777) == 0600);
    struct rlimit cap;
    CHECK(!getrlimit(RLIMIT_AS, &cap) && cap.rlim_max <= (512UL << 20));
    CHECK(!getrlimit(RLIMIT_CPU, &cap) && cap.rlim_max <= 120);
    CHECK(!getrlimit(RLIMIT_FSIZE, &cap) && cap.rlim_max <= 65536);
    CHECK(!getrlimit(RLIMIT_NOFILE, &cap) && cap.rlim_max <= 64);
    CHECK(!getrlimit(RLIMIT_CORE, &cap) && cap.rlim_max == 0);
    struct __user_cap_header_struct h = { .version = _LINUX_CAPABILITY_VERSION_3 };
    struct __user_cap_data_struct caps[2] = {{0}};
    CHECK(syscall(SYS_capget, &h, caps) == 0);
    CHECK(!caps[0].effective && !caps[1].effective && !caps[0].permitted && !caps[1].permitted);
    CHECK(prctl(PR_GET_NO_NEW_PRIVS, 0, 0, 0, 0) == 1);
    struct ifaddrs *interfaces;
    CHECK(getifaddrs(&interfaces) == 0);
    for (struct ifaddrs *p = interfaces; p; p = p->ifa_next)
        CHECK(p->ifa_flags & IFF_LOOPBACK);
    freeifaddrs(interfaces);
    struct sockaddr_un path = {.sun_family = AF_UNIX, .sun_path = "/r/aci/manager.sock"};
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    CHECK(fd >= 0 && !connect(fd, (struct sockaddr *)&path, sizeof(path)));
    struct ucred peer;
    socklen_t len = sizeof(peer);
    CHECK(!getsockopt(fd, SOL_SOCKET, SO_PEERCRED, &peer, &len) && peer.uid == geteuid());
    CHECK(write(fd, "ok", 2) == 2);
    close(fd);
    CHECK(write(STDOUT_FILENO, "ok", 2) == 2);
    return 0;
}
