import java.io.File;
import java.io.IOException;
import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.net.URI;
import java.nio.file.FileSystem;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.NoSuchFileException;
import java.nio.file.Path;
import java.util.Map;

/** Does what Gradle and its plugins do that a sandbox might keep a JVM from. */
public class Probe {
    public static void main(String[] arguments) throws Exception {
        Path made = File.createTempFile("probe", ".txt").toPath();
        // The folder's own can differ, as macOS's temporary folder is behind a link.
        Path real = made.getParent().toRealPath().resolve(made.getFileName());
        check("its real path is found", made.toRealPath().equals(real));
        check("a file that isn't there has no real path", !hasRealPath(made.resolveSibling("none")));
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
            check("its processes can talk", server.accept().isConnected());
        }
        // Or Gradle's own process would outlive the build.
        check(
                "Gradle uses no native code where it would leave its process group",
                System.getProperty("os.name").startsWith("Windows") || "false".equals(System.getProperty("org.gradle.native")));
        // On every address, as Gradle asks the process that holds a lock for it.
        try (DatagramSocket asked = new DatagramSocket(); DatagramSocket asks = new DatagramSocket()) {
            asked.setSoTimeout(10_000);
            InetAddress here = InetAddress.getLoopbackAddress();
            asks.send(new DatagramPacket(new byte[] {7}, 1, here, asked.getLocalPort()));
            DatagramPacket heard = new DatagramPacket(new byte[1], 1);
            asked.receive(heard);
            check("its processes can ask for a lock", heard.getData()[0] == 7);
        }
        System.out.println("probe: everything worked");
    }

    private static boolean hasRealPath(Path path) throws IOException {
        try {
            path.toRealPath();
            return true;
        } catch (NoSuchFileException missing) {
            return false;
        }
    }

    private static void check(String what, boolean worked) {
        if (!worked) {
            throw new AssertionError("not so: " + what);
        }
    }
}
