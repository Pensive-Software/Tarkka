# The sandbox's Java agent

Gradle and Maven run in a Windows sandbox, an AppContainer, which can't open its drive's root or the folders above those it's given. Three things in the JDK ask Windows about those and fail, though the files they're about can be used:

| Method | Asks | What fails without it |
|---|---|---|
| `java.io.WinNTFileSystem.getNameMax` | How long a name may be on the drive | `File.createTempFile`, so Gradle doesn't start |
| `sun.nio.fs.WindowsLinkSupport.getRealPath` | The name of each folder above | `Path.toRealPath`, so Java 24 and later don't start |
| `sun.nio.fs.WindowsNativeDispatcher.GetVolumeInformation` | Whether the drive is read-only | `Files.isWritable`, so a jar can't be changed as a file system, as Fabric's Loom does |

The agent replaces the bodies of these three with what's so for a folder on NTFS, except that a path's links stay in its real path. It lets a JVM reach nothing it couldn't: the sandbox decides that, outside the JVM. It changes nothing on other systems, where it isn't used.

`sandbox-agent.jar` is built from `src` and committed, so building Tarkka needs no JDK. After changing the source, build it again with a JDK from 11 to 25, and run the `plugin` crate's `build` tests, which try it on each JDK on the machine:

```sh
cd crates/plugin/java-agent
javac -Xlint:-options --release 8 -d classes src/tarkka/sandbox/*.java
jar --create --date=2020-01-01T00:00:00Z --file sandbox-agent.jar --manifest manifest.txt -C classes .
rm -r classes
```
