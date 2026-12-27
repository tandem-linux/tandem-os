// The production entry point consumes one systemd user socket. It never
// opens a TCP listener unless the developer explicitly selects --listen.
package main

import (
	"context"
	"errors"
	"flag"
	"fmt"
	"io"
	"log"
	"net"
	"net/http"
	"os"
	"os/signal"
	"strconv"
	"sync"
	"syscall"
	"time"
)

func listen(dev string) (net.Listener, error) {
	if dev != "" {
		host, _, err := net.SplitHostPort(dev)
		if err != nil || host != "127.0.0.1" || os.Getenv("LISTEN_FDS") != "" {
			return nil, errors.New("--listen requires 127.0.0.1:PORT without socket activation")
		}
		return net.Listen("tcp4", dev)
	}
	if os.Getenv("LISTEN_PID") != strconv.Itoa(os.Getpid()) || os.Getenv("LISTEN_FDS") != "1" {
		return nil, errors.New("expected one systemd user socket")
	}
	f := os.NewFile(3, "systemd")
	if f == nil {
		return nil, errors.New("no descriptor 3")
	}
	defer f.Close()
	l, err := net.FileListener(f)
	if err != nil {
		return nil, errors.New("bad listener")
	}
	if l.Addr().Network() != "unix" {
		l.Close()
		return nil, errors.New("expected an AF_UNIX stream")
	}
	return l, nil
}

func sameUser(c *net.UnixConn) bool {
	raw, err := c.SyscallConn()
	if err != nil {
		return false
	}
	valid := false
	err = raw.Control(func(fd uintptr) {
		cred, e := syscall.GetsockoptUcred(int(fd), syscall.SOL_SOCKET, syscall.SO_PEERCRED)
		valid = e == nil && cred.Uid == uint32(os.Geteuid())
	})
	return err == nil && valid
}

type localListener struct {
	net.Listener
	slots chan struct{}
}

func (l localListener) Accept() (net.Conn, error) {
	for {
		c, err := l.Listener.Accept()
		if err != nil {
			return nil, err
		}
		if u, ok := c.(*net.UnixConn); ok && !sameUser(u) {
			c.Close()
			continue
		}
		select {
		case l.slots <- struct{}{}:
			return &limitedConn{Conn: c, slots: l.slots}, nil
		default:
			c.Close()
		}
	}
}

type limitedConn struct {
	net.Conn
	slots chan struct{}
	once  sync.Once
}

func (c *limitedConn) Close() error {
	err := c.Conn.Close()
	c.once.Do(func() { <-c.slots })
	return err
}

// Activated listeners remain owned by systemd after a clean idle exit.
func serve(l net.Listener, g *gateway, activated bool) error {
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	server := &http.Server{
		Handler: g, ReadHeaderTimeout: 5 * time.Second, ReadTimeout: 10 * time.Second,
		WriteTimeout: 55 * time.Second, IdleTimeout: 10 * time.Second, MaxHeaderBytes: 16384,
		ErrorLog:    log.New(io.Discard, "", 0),
		BaseContext: func(net.Listener) context.Context { return ctx },
	}
	if activated {
		var connections int
		const delay = 90 * time.Second
		var mu sync.Mutex
		var cancelIdle *time.Timer
		start := func() {
			cancelIdle = time.AfterFunc(delay, func() {
				mu.Lock()
				defer mu.Unlock()
				if connections == 0 {
					stop()
				}
			})
		}
		start()
		server.ConnState = func(_ net.Conn, state http.ConnState) {
			mu.Lock()
			defer mu.Unlock()
			switch state {
			case http.StateNew:
				connections++
				cancelIdle.Stop()
			case http.StateClosed, http.StateHijacked:
				connections--
				if connections == 0 {
					start()
				}
			}
		}
	}
	stopped := make(chan struct{})
	go func() {
		<-ctx.Done()
		timeout, cancel := context.WithTimeout(context.Background(), 3*time.Second)
		defer cancel()
		if err := server.Shutdown(timeout); err != nil {
			server.Close()
		}
		close(stopped)
	}()
	err := server.Serve(localListener{l, make(chan struct{}, 16)})
	if errors.Is(err, http.ErrServerClosed) {
		<-stopped
		return nil
	}
	return errors.New("listener failed")
}

func run() error {
	dev := flag.String("listen", "", "development only: 127.0.0.1:PORT")
	flag.Parse()
	if flag.NArg() != 0 {
		return errors.New("unexpected arguments")
	}
	g, err := newGateway()
	if err != nil {
		return err
	}
	l, err := listen(*dev)
	if err != nil {
		return err
	}
	if *dev != "" {
		fmt.Printf("listening on %s\n", l.Addr())
	}
	return serve(l, g, *dev == "")
}

func main() {
	if err := run(); err != nil {
		fmt.Fprintln(os.Stderr, "tandem-wish:", err)
		os.Exit(1)
	}
}
