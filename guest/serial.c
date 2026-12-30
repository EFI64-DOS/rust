// SPDX-License-Identifier: MIT
// Dedicated COM2 channel for the optional QEMU build service.
#include <driver.h>
#include <errno.h>
static int busy;
static unsigned char get(unsigned reg) {
    unsigned char v;
    __asm__ volatile("inb %w1,%0":"=a"(v):"d"(0x2f8+reg));
    return v;
}
static void put(unsigned reg,unsigned char v) {
    __asm__ volatile("outb %0,%w1"::"a"(v),"d"(0x2f8+reg));
}
static int start(void *p,int flags) {
    if (busy) return -EBUSY;
    if (get(5)==255) return -ENODEV;
    busy=1;
    put(3,0x80); put(0,1); put(1,0); // 115200
    put(3,3); put(1,0); put(2,7); put(4,3);
    return 0;
}
static int stop(void *p) { busy=0; return 0; }
static ssize_t receive(void *p,void *buf,size_t len,off_t off) {
    size_t n=0;
    while (n<len && n<256 && (get(5)&1)) ((unsigned char *)buf)[n++]=get(0);
    return n;
}
static ssize_t send(void *p,const void *buf,size_t len,off_t off) {
    size_t n=0;
    while (n<len && n<256 && (get(5)&32)) put(0,((const unsigned char *)buf)[n++]);
    return n;
}
static const edos_dev_ops_t ops={start,stop,receive,send};
int edos_driver(const edos_driver_api_t *api,int action) {
    if (api->abi!=EDOS_DRIVER_ABI) return -EINVAL;
    if (action==EDOS_DRIVER_UNLOAD) return api->unregister_device(api->owner,"rustbuild");
    return api->register_device(api->owner,"rustbuild",&ops,NULL);
}
