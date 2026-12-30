// SPDX-License-Identifier: MIT
// Unix VFS calls used by bundled SQLite on EFI64-DOS.
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <unistd.h>
extern int edos_mtime(int, uint64_t);

int access(const char *path, int mode) {
  struct stat st;
  if (mode & ~7) {
    errno = EINVAL;
    return -1;
  }
  if (stat(path, &st))
    return -1;
  uid_t uid = getuid();
  if (!uid)
    return 0;
  int bits = st.st_mode >> (uid == st.st_uid        ? 6
                            : getgid() == st.st_gid ? 3
                                                    : 0);
  if ((bits & mode) == mode)
    return 0;
  errno = EACCES;
  return -1;
}

int fchown(int fd, uid_t owner, gid_t group) {
  struct stat st;
  if (fstat(fd, &st))
    return -1;
  if ((owner == (uid_t)-1 || owner == st.st_uid) &&
      (group == (gid_t)-1 || group == st.st_gid))
    return 0;
  errno = ENOTSUP;
  return -1;
}

int utimes(const char *path, const struct timeval times[2]) {
  struct timeval now;
  if (!times && gettimeofday(&now, 0))
    return -1;
  int fd = open(path, O_RDONLY);
  if (fd < 0)
    return -1;
  int rc = edos_mtime(fd, times ? times[1].tv_sec : now.tv_sec);
  int saved = errno;
  close(fd);
  errno = saved;
  return rc;
}
