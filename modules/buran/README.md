# Buran

Buran is an optional container workspace in JDE for Apple silicon Macs. It can run Docker Engine inside a dedicated [Colima](https://github.com/abiosoft/colima) Linux VM while Docker Desktop is closed. You can also select an existing local engine. Images, containers and volumes belong to the selected engine. Switching engines does not migrate them.

## Start with a project

1. Install the command line tools once. With Homebrew, run `brew install colima docker docker-compose docker-buildx`. An existing Docker Engine only needs its client tools.
2. Open a trusted project in JDE 0.2.0. Choose **Modules → Buran → Install** in a build with its signed catalog. Review the publisher, interactive tab and container permissions.
3. Choose **Start Engine** for `jde-buran`. The first start downloads a Linux VM. Defaults are 2 CPUs, 2 GiB of memory and a 16 GiB disk. Change these under **Buran Settings** before starting. A disk can grow but cannot shrink in place.
4. Leave file sharing off for named volumes and normal image builds. For bind mounts, explicitly share the open project at VM start. This grants the VM read and write access to that directory. To change the share, stop the VM and start it again. Stopping affects every container in that VM.
5. Open **Compose**, select a project-relative YAML file and review the command, project name and optional service. Use **Up** to create and start the services. **Down** removes project containers and networks and preserves named volumes. Select the same file and project name when returning to the stack.

Closing a tab ends its interactive shell connection. The engine and its containers continue running. Use **Stop VM** when you are done with the managed VM. JDE does not start the VM on application launch.

## Work in one tab

| View | Actions |
| --- | --- |
| Overview | Select a project from JDE's native navigator. Follow CPU, memory, network throughput, services, exposed ports and recent events. |
| Containers | Search or filter, start, stop, restart, pause, resume, rename and remove. Select a service to follow logs, open an interactive terminal, inspect configuration, review processes and filesystem changes or see statistics. |
| Dependencies | Explore Compose dependencies, shared networks, port mappings and mounted volumes. Select a service without losing the inspector. Shared network membership does not indicate traffic. |
| Images | Pull or tag images, build a local Dockerfile with Buildx, inspect the layers, run a container, push a tag after review or remove an image. |
| Volumes and networks | Create, inspect and remove individual resources. Attach or detach a container on a network. Docker checks references before removal. |
| Compose | Review configuration, pull, build, bring up, start, stop, restart, read logs or bring down a stack. Project paths must stay inside the open folder. |
| Builds | Read Buildx history, duration, results and logs. History requires a Buildx version that supports `buildx history`. |
| System & Storage | Check the engine version, VM capacity and disk use by resource type. Copy the connection settings into a terminal when needed. |

Buran supports English and Russian. It remembers engine selection, resource limits and refresh interval. It does not remember consent to share the project. If a selected engine goes offline, Buran stays on that engine.

## Work across modules

In JDE 0.2.0, [enable both modules](../../docs/modules.md#work-across-modules) in the same profile and open a trusted project.

Select a published TCP port on a running local container. For a database, review the suggested driver or choose one manually. Kepler or Hubble receives the local address, published port, driver and container name. Add credentials and connect in the destination module.

For web services, choose Horizon or the system browser. Buran suggests a protocol for common web ports using the port inside the container. Choose HTTP or HTTPS yourself for a custom port. Use **Other Protocol…** to override a suggestion. Buran checks the binding again before sending a link.

Use **More Actions → Link to Mission Task** to attach a local container. A link identifies the original engine and container ID. If you recreate a container, attach the replacement separately.

To manage a remote engine, share Docker from a connected Pioneer session. Check the SSH server name in Buran. You can list containers, read logs and confirm start, stop, restart, pause or resume actions. **Local Docker** ends the share and refreshes the local inventory. If access ends or a request times out, a command may already have reached the server. Reopen Docker from Pioneer and check the actual state before repeating an action. Buran never redirects a remote operation to the local daemon.

## Use the managed engine from a shell

Run these commands in the terminal session that needs Buran. Do not change your default Docker context.

```sh
unset DOCKER_CONTEXT
export DOCKER_HOST="unix://$HOME/.colima/jde-buran/docker.sock"
export DOCKER_CONFIG="$HOME/.colima/jde-buran/jde-docker"
docker info
docker compose ls
```

The managed configuration is separate from Docker Desktop credentials. For a private registry, configure an appropriate credential helper there and authenticate with the Docker CLI in that session. Never put registry tokens in a project file. For other local engines Buran uses their sockets and the normal Docker client configuration.

## Trust and limits

The **Containers** grant is powerful. An approved module can run code through the selected daemon and read container data, including logs. Review the project, Dockerfile, Compose files, included files, environment, build context and existing engine resources before running. Keep secrets out of build contexts with `.dockerignore`. Inspection masks selected sensitive fields. Logs, commands, build history and application output can still contain secrets.

Standalone port mappings bind to loopback. Compose ports that may be reachable from other machines require an additional confirmation. Buran checks the resolved Compose model and rejects privileged workloads, host namespaces, API socket requests, additional capabilities and unsupported mount or build options. These checks complement project trust. Compose itself reads files during resolution. Use a disposable environment for unfamiliar projects.

The host accepts known local Unix sockets only. The managed profile is `jde-buran`. Other choices are default Colima, Docker Desktop, OrbStack and the default local Docker socket. Only the managed profile has VM controls. There is no automatic fallback, force removal or global prune. Cancelling a CLI job may leave resources the daemon already created. Refresh before retrying.

A broker result is limited to 750 KiB. Container log responses keep up to 96 KiB of the requested tail. A terminal requires a running container with a supported shell. Very large outputs may require the CLI. This version covers local Docker development. Kubernetes, Docker Scout, Docker Desktop Extensions, hosted services and a Windows VM manager are outside this version.

See the [verification guide](VERIFICATION.md) and the [JDE module contract](../../docs/modules.md#buran-container-workspace).
