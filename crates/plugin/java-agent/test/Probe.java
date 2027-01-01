import java.io.File;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.net.URI;
import java.nio.file.FileSystem;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Map;

/** Does what Gradle and its plugins do that a Windows sandbox would keep a JVM from. */
public class Probe {
    public static void main(String[] arguments) throws Exception {
        Path made = File.createTempFile("probe", ".txt").toPath();
        // The folder's own can differ, as macOS's temporary folder is behind a link.
        Path real = made.getParent().toRealPath().resolve(made.getFileName());
        check("its real path is found", made.toRealPath().equals(real));
        check("it can be written to", Files.isWritable(made));
        Path archive = made.resolveSibling("probe.jar");
        Files.deleteIfExists(archive);
        URI address = URI.create("jar:" + archive.toUri());
        try (FileSystem files = FileSystems.newFileSystem(address, Map.of("create", "true"))) {
            Files.writeString(files.getPath("/first"), "first");
        }
        try (FileSystem files = FileSystems.newFileSystem(archive, (ClassLoader) null)) {
            Files.createDirectory(files.getPath("/folder"));
        }
        try (ServerSocket server = new ServerSocket(0, 1, InetAddress.getLoopbackAddress());
                Socket client = new Socket(server.getInetAddress(), server.getLocalPort())) {
            check("its processes can talk", client.isConnected());
        }
        System.out.println("probe: everything worked");
    }

    private static void check(String what, boolean worked) {
        if (!worked) {
            throw new AssertionError("not so: " + what);
        }
    }
}
