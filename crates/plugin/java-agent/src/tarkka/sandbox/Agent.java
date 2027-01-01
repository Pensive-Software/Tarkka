package tarkka.sandbox;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;

/** See README.md: lets a JVM work in a Windows sandbox, which can't read its drive's root. */
public final class Agent implements ClassFileTransformer {
    private static final String FILES = "java/io/WinNTFileSystem";
    private static final String LINKS = "sun/nio/fs/WindowsLinkSupport";
    private static final String CALLS = "sun/nio/fs/WindowsNativeDispatcher";
    private static final String VOLUME = CALLS + "$VolumeInformation";

    public static void premain(String arguments, Instrumentation instrumentation) {
        instrumentation.addTransformer(new Agent(), true);
        for (String name : new String[] {FILES, LINKS, CALLS}) {
            try {
                instrumentation.retransformClasses(Class.forName(name.replace('/', '.'), false, null));
            } catch (Throwable error) {
                // Another system, or a JDK without it.
            }
        }
    }

    @Override
    public byte[] transform(
            ClassLoader loader, String name, Class<?> loaded, ProtectionDomain domain, byte[] bytes) {
        try {
            if (FILES.equals(name)) {
                return rewrite(bytes, "getNameMax", "(Ljava/lang/String;)I", Agent::nameMax);
            }
            if (LINKS.equals(name)) {
                return rewrite(
                        bytes,
                        "getRealPath",
                        "(Lsun/nio/fs/WindowsPath;Z)Ljava/lang/String;",
                        Agent::realPath);
            }
            if (CALLS.equals(name)) {
                return rewrite(
                        bytes,
                        "GetVolumeInformation",
                        "(Ljava/lang/String;)L" + VOLUME + ";",
                        Agent::volumeInformation);
            }
        } catch (IOException | RuntimeException error) {
            System.err.println("tarkka: couldn't change " + name + ": " + error);
        }
        return null;
    }

    /** Writes a method's new instructions, which need at most three slots of stack. */
    private interface Body {
        void write(DataOutputStream code, Pool pool) throws IOException;
    }

    /** Returns the longest name NTFS allows. */
    private static void nameMax(DataOutputStream code, Pool pool) throws IOException {
        code.writeByte(0x11); // sipush
        code.writeShort(255);
        code.writeByte(0xac); // ireturn
    }

    /** Returns what {@link RealPath#of} does. */
    private static void realPath(DataOutputStream code, Pool pool) throws IOException {
        code.writeByte(0x2a); // aload_0
        code.writeByte(0x1b); // iload_1
        code.writeByte(0xb8); // invokestatic
        code.writeShort(
                pool.member(
                        METHOD,
                        "tarkka/sandbox/RealPath",
                        "of",
                        "(Ljava/nio/file/Path;Z)Ljava/lang/String;"));
        code.writeByte(0xb0); // areturn
    }

    /** Returns that it's NTFS and can be written to, with no name. */
    private static void volumeInformation(DataOutputStream code, Pool pool) throws IOException {
        code.writeByte(0xbb); // new
        code.writeShort(pool.type(VOLUME));
        code.writeByte(0x59); // dup
        code.writeByte(0xb7); // invokespecial
        code.writeShort(pool.member(METHOD, VOLUME, "<init>", "()V"));
        String[][] fields = {{"fileSystemName", "NTFS"}, {"volumeName", ""}};
        for (String[] field : fields) {
            code.writeByte(0x59); // dup
            code.writeByte(0x13); // ldc_w
            code.writeShort(pool.string(field[1]));
            code.writeByte(0xb5); // putfield
            code.writeShort(pool.member(FIELD, VOLUME, field[0], "Ljava/lang/String;"));
        }
        code.writeByte(0xb0); // areturn
    }

    private static final int FIELD = 9;
    private static final int METHOD = 10;

    /** The constants added to a class's own. */
    private static final class Pool {
        private final ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        private final DataOutputStream out = new DataOutputStream(bytes);
        private int count;

        Pool(int count) {
            this.count = count;
        }

        int text(String text) throws IOException {
            out.writeByte(1);
            out.writeUTF(text);
            return count++;
        }

        int type(String name) throws IOException {
            return reference(7, text(name));
        }

        int string(String text) throws IOException {
            return reference(8, text(text));
        }

        int member(int kind, String type, String name, String descriptor) throws IOException {
            int nameAndType = pair(12, text(name), text(descriptor));
            return pair(kind, type(type), nameAndType);
        }

        private int reference(int kind, int to) throws IOException {
            out.writeByte(kind);
            out.writeShort(to);
            return count++;
        }

        private int pair(int kind, int first, int second) throws IOException {
            out.writeByte(kind);
            out.writeShort(first);
            out.writeShort(second);
            return count++;
        }
    }

    /** {@code bytes} with the body of one method replaced, or null when it has no such method. */
    private static byte[] rewrite(
            byte[] bytes, String method, String descriptor, Body body)
            throws IOException {
        DataInputStream in = new DataInputStream(new ByteArrayInputStream(bytes));
        ByteArrayOutputStream written = new ByteArrayOutputStream(bytes.length + 256);
        DataOutputStream out = new DataOutputStream(written);
        out.writeLong(in.readLong());
        int constants = in.readUnsignedShort();
        String[] texts = new String[constants];
        ByteArrayOutputStream pool = new ByteArrayOutputStream();
        DataOutputStream poolOut = new DataOutputStream(pool);
        for (int i = 1; i < constants; i++) {
            int tag = in.readUnsignedByte();
            poolOut.writeByte(tag);
            switch (tag) {
                case 1:
                    texts[i] = in.readUTF();
                    poolOut.writeUTF(texts[i]);
                    break;
                case 5:
                case 6:
                    poolOut.writeLong(in.readLong());
                    i++;
                    break;
                case 7:
                case 8:
                case 16:
                case 19:
                case 20:
                    poolOut.writeShort(in.readUnsignedShort());
                    break;
                case 15:
                    poolOut.writeByte(in.readUnsignedByte());
                    poolOut.writeShort(in.readUnsignedShort());
                    break;
                default:
                    poolOut.writeInt(in.readInt());
            }
        }
        ByteArrayOutputStream code = new ByteArrayOutputStream();
        Pool added = new Pool(constants);
        body.write(new DataOutputStream(code), added);
        out.writeShort(added.count);
        pool.writeTo(out);
        added.bytes.writeTo(out);

        copy(in, out, 6); // flags, this, super
        int interfaces = in.readUnsignedShort();
        out.writeShort(interfaces);
        copy(in, out, interfaces * 2);
        boolean found = false;
        for (int kind = 0; kind < 2; kind++) {
            int members = in.readUnsignedShort();
            out.writeShort(members);
            for (int i = 0; i < members; i++) {
                copy(in, out, 2);
                int nameAt = in.readUnsignedShort();
                int descriptorAt = in.readUnsignedShort();
                out.writeShort(nameAt);
                out.writeShort(descriptorAt);
                boolean replaced =
                        kind == 1
                                && method.equals(texts[nameAt])
                                && descriptor.equals(texts[descriptorAt]);
                int attributes = in.readUnsignedShort();
                out.writeShort(attributes);
                for (int j = 0; j < attributes; j++) {
                    int attribute = in.readUnsignedShort();
                    int length = in.readInt();
                    out.writeShort(attribute);
                    if (replaced && "Code".equals(texts[attribute])) {
                        in.skipBytes(length);
                        out.writeInt(12 + code.size());
                        out.writeShort(3); // stack
                        out.writeShort(2); // locals
                        out.writeInt(code.size());
                        code.writeTo(out);
                        out.writeInt(0); // no handlers, no attributes
                        found = true;
                    } else {
                        out.writeInt(length);
                        copy(in, out, length);
                    }
                }
            }
        }
        copy(in, out, in.available());
        return found ? written.toByteArray() : null;
    }

    private static void copy(DataInputStream in, DataOutputStream out, int length)
            throws IOException {
        byte[] bytes = new byte[length];
        in.readFully(bytes);
        out.write(bytes);
    }
}
